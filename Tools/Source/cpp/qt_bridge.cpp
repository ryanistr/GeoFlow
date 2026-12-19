#include "qt_bridge.h"

#include <QApplication>
#include <QCoreApplication>
#include <QDesktopServices>
#include <QDir>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontDatabase>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QSettings>
#include <QTimer>
#include <QUrl>

#include <cstdio>
#include <initializer_list>
#include <mutex>

namespace {
std::mutex g_bridge_mu;
GeoFlowBridge* g_active_bridge = nullptr;

struct ActiveBridgeGuard {
    explicit ActiveBridgeGuard(GeoFlowBridge* b) {
        std::lock_guard<std::mutex> lock(g_bridge_mu);
        g_active_bridge = b;
    }
    ~ActiveBridgeGuard() {
        std::lock_guard<std::mutex> lock(g_bridge_mu);
        g_active_bridge = nullptr;
    }
};
}  // namespace

static QString resolveFontFamily(std::initializer_list<const char*> candidates, const QString& fallback) {
    for (const char* name : candidates) {
        const QString fam = QString::fromUtf8(name);
        if (QFontDatabase::hasFamily(fam)) {
            return fam;
        }
    }
    return fallback;
}

GeoFlowBridge::GeoFlowBridge(void* rust_ctx, RustDispatchFn dispatch_fn, QObject* parent)
    : QObject(parent)
    , m_rustCtx(rust_ctx)
    , m_dispatchFn(dispatch_fn)
    , m_fontSans(resolveFontFamily(
          {"Inter", "IBM Plex Sans", "Segoe UI Variable Text", "Segoe UI",
           "Noto Sans", "Cantarell", "DejaVu Sans"},
          QStringLiteral("sans-serif")
      ))
    , m_fontMono(resolveFontFamily(
          {"IBM Plex Mono", "JetBrains Mono", "Cascadia Mono", "SF Mono",
           "Consolas", "DejaVu Sans Mono"},
          QStringLiteral("monospace")
      )) {}

void GeoFlowBridge::dispatch(const QString& cmd, const QVariantMap& args) {
    if (!m_dispatchFn) {
        return;
    }
    const QByteArray cmdUtf8 = cmd.toUtf8();
    const QJsonDocument doc(QJsonObject::fromVariantMap(args));
    const QByteArray argUtf8 = doc.toJson(QJsonDocument::Compact);
    m_dispatchFn(m_rustCtx, cmdUtf8.constData(), argUtf8.constData());
}

QString GeoFlowBridge::readSetting(const QString& key, const QString& fallback) const {
    QSettings settings(QStringLiteral("GeoFlow"), QStringLiteral("GeoFlow"));
    return settings.value(key, fallback).toString();
}

void GeoFlowBridge::writeSetting(const QString& key, const QString& value) const {
    QSettings settings(QStringLiteral("GeoFlow"), QStringLiteral("GeoFlow"));
    settings.setValue(key, value);
    settings.sync();
}

QString GeoFlowBridge::chooseExistingDir(const QString& title, const QString& startDir) const {
    return QFileDialog::getExistingDirectory(nullptr, title, startDir);
}

QStringList GeoFlowBridge::chooseOpenFiles(const QString& title, const QString& startDir, const QString& filter) const {
    return QFileDialog::getOpenFileNames(nullptr, title, startDir, filter);
}

QString GeoFlowBridge::chooseSaveFile(const QString& title, const QString& startPath, const QString& filter) const {
    return QFileDialog::getSaveFileName(nullptr, title, startPath, filter);
}

void GeoFlowBridge::openLocalPath(const QString& path) const {
    if (!path.isEmpty()) {
        QDesktopServices::openUrl(QUrl::fromLocalFile(path));
    }
}

void GeoFlowBridge::revealLocalPath(const QString& path) const {
    if (path.isEmpty()) {
        return;
    }
    const QFileInfo info(path);
    const QString target = info.isDir() ? info.absoluteFilePath() : info.absolutePath();
    QDesktopServices::openUrl(QUrl::fromLocalFile(target));
}

QStringList GeoFlowBridge::urlsToLocalPaths(const QList<QUrl>& urls) const {
    QStringList out;
    out.reserve(urls.size());
    for (const QUrl& u : urls) {
        if (u.isLocalFile()) {
            out.append(u.toLocalFile());
        }
    }
    return out;
}

void GeoFlowBridge::onRustEvent(const QByteArray& jsonBytes) {
    QJsonParseError err{};
    const QJsonDocument doc = QJsonDocument::fromJson(jsonBytes, &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject()) {
        return;
    }
    const QJsonObject obj = doc.object();
    const QString kind = obj.value(QStringLiteral("kind")).toString();
    if (kind == QStringLiteral("state")) {
        m_state = obj.value(QStringLiteral("data")).toObject().toVariantMap();
        emit stateChanged();
    } else if (kind == QStringLiteral("log")) {
        if (obj.value(QStringLiteral("clear")).toBool(false)) {
            emit logCleared();
        }
        QStringList lines;
        const QJsonArray arr = obj.value(QStringLiteral("lines")).toArray();
        lines.reserve(arr.size());
        for (const QJsonValue& v : arr) {
            lines.append(v.toString());
        }
        emit logAppended(lines);
    } else if (kind == QStringLiteral("prompt")) {
        emit promptRequested(obj.value(QStringLiteral("data")).toObject().toVariantMap());
    } else if (kind == QStringLiteral("toast")) {
        emit toastRequested(
            obj.value(QStringLiteral("message")).toString(),
            obj.value(QStringLiteral("isError")).toBool(false)
        );
    }
}

extern "C" void geoflow_qt_push_event(void* bridge_ptr, const char* ptr, size_t len) {
    if (!bridge_ptr || !ptr) {
        return;
    }
    std::lock_guard<std::mutex> lock(g_bridge_mu);
    if (g_active_bridge != bridge_ptr) {
        return;
    }
    QByteArray copy(ptr, static_cast<qsizetype>(len));
    QMetaObject::invokeMethod(
        g_active_bridge,
        "onRustEvent",
        Qt::AutoConnection,
        Q_ARG(QByteArray, copy)
    );
}

static void init_geoflow_resources() {
    Q_INIT_RESOURCE(geoflow);
}

extern "C" int geoflow_qt_run_app(
    const char* qrc_entry_url,
    bool smoke_test,
    void* rust_ctx,
    RustDispatchFn dispatch_fn,
    BridgeReadyFn ready_fn
) {
    init_geoflow_resources();
    int argc = 1;
    char arg0[] = "geoflow";
    char* argv[] = {arg0, nullptr};

#ifndef Q_OS_WIN
    // Windows needs its native platform theme; the generic one breaks window creation.
    if (!qEnvironmentVariableIsSet("QT_QPA_PLATFORMTHEME")) {
        qputenv("QT_QPA_PLATFORMTHEME", QByteArrayLiteral("generic"));
    }
#endif
#ifndef Q_OS_WIN
    // The Windows software renderer crashes at window creation; use its default RHI there.
    if (!qEnvironmentVariableIsSet("QT_QUICK_BACKEND") && !qEnvironmentVariableIsSet("QSG_RHI_BACKEND")) {
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    }
#endif

    QQuickStyle::setStyle(QStringLiteral("Basic"));
    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("GeoFlow"));
    app.setOrganizationName(QStringLiteral("GeoFlow"));
    app.setApplicationDisplayName(QStringLiteral("GeoFlow"));

    GeoFlowBridge bridge(rust_ctx, dispatch_fn);
    ActiveBridgeGuard bridgeGuard(&bridge);
    const QByteArray initTheme = bridge.readSetting(QStringLiteral("theme"), QStringLiteral("dark")).toUtf8();
    const QByteArray initLang = bridge.readSetting(QStringLiteral("language"), QStringLiteral("en")).toUtf8();
    if (ready_fn) {
        ready_fn(rust_ctx, &bridge, initTheme.constData(), initLang.constData());
    }

    QQmlApplicationEngine engine;
    const QString appDir = QCoreApplication::applicationDirPath();
    QStringList importPaths;
    for (const QString& p : engine.importPathList()) {
        if (p == appDir || p.startsWith(QStringLiteral("/mnt/"))) {
            continue;
        }
        importPaths.append(p);
    }
    engine.setImportPathList(importPaths);
    engine.rootContext()->setContextProperty(QStringLiteral("backend"), &bridge);
    const QUrl url(QString::fromUtf8(qrc_entry_url));
    bool loadFailed = false;
    QObject::connect(
        &engine,
        &QQmlApplicationEngine::objectCreationFailed,
        &app,
        [&]() {
            loadFailed = true;
            app.exit(1);
        },
        Qt::QueuedConnection
    );
    engine.load(url);
    if (engine.rootObjects().isEmpty() || loadFailed) {
        return 1;
    }

    if (smoke_test) {
        const QString shotOut = qEnvironmentVariableIsSet("GEOFLOW_SCREENSHOT_OUT")
            ? qEnvironmentVariable("GEOFLOW_SCREENSHOT_OUT").trimmed()
            : QString();
        if (!shotOut.isEmpty()) {
            QTimer::singleShot(450, &app, [&engine, &app, shotOut]() {
                if (!engine.rootObjects().isEmpty()) {
                    QQuickWindow* qwin = qobject_cast<QQuickWindow*>(engine.rootObjects().first());
                    if (qwin) {
                        const QImage img = qwin->grabWindow();
                        if (img.isNull()) {
                            std::fprintf(stderr, "GEOFLOW_SCREENSHOT_OUT: grabWindow() returned null image\n");
                        } else {
                            const QFileInfo fi(shotOut);
                            if (!fi.absolutePath().isEmpty()) {
                                QDir().mkpath(fi.absolutePath());
                            }
                            if (!img.save(shotOut)) {
                                std::fprintf(stderr, "GEOFLOW_SCREENSHOT_OUT: failed to save %s\n", shotOut.toUtf8().constData());
                            }
                        }
                    } else {
                        std::fprintf(stderr, "GEOFLOW_SCREENSHOT_OUT: root object is not a QQuickWindow\n");
                    }
                } else {
                    std::fprintf(stderr, "GEOFLOW_SCREENSHOT_OUT: no root objects to capture\n");
                }
                app.quit();
            });
        } else {
            QTimer::singleShot(150, &app, [&app]() { app.quit(); });
        }
    }
    return app.exec();
}
