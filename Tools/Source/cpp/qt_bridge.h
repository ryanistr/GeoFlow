#pragma once

#include <QObject>
#include <QByteArray>
#include <QList>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QVariantMap>

using RustDispatchFn = void (*)(void* ctx, const char* cmd, const char* arg_json);
using BridgeReadyFn = void (*)(void* ctx, void* bridge_ptr, const char* theme_utf8, const char* lang_utf8);

class GeoFlowBridge : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY stateChanged)
    Q_PROPERTY(QString fontSans READ fontSans CONSTANT)
    Q_PROPERTY(QString fontMono READ fontMono CONSTANT)

public:
    explicit GeoFlowBridge(void* rust_ctx, RustDispatchFn dispatch_fn, QObject* parent = nullptr);

    QVariantMap state() const { return m_state; }
    QString fontSans() const { return m_fontSans; }
    QString fontMono() const { return m_fontMono; }

    Q_INVOKABLE void dispatch(const QString& cmd, const QVariantMap& args = QVariantMap());
    Q_INVOKABLE QString readSetting(const QString& key, const QString& fallback = QString()) const;
    Q_INVOKABLE void writeSetting(const QString& key, const QString& value) const;
    Q_INVOKABLE QString chooseExistingDir(const QString& title, const QString& startDir) const;
    Q_INVOKABLE QStringList chooseOpenFiles(const QString& title, const QString& startDir, const QString& filter) const;
    Q_INVOKABLE QString chooseSaveFile(const QString& title, const QString& startPath, const QString& filter) const;
    Q_INVOKABLE void openLocalPath(const QString& path) const;
    Q_INVOKABLE void revealLocalPath(const QString& path) const;
    Q_INVOKABLE QStringList urlsToLocalPaths(const QList<QUrl>& urls) const;

public slots:
    void onRustEvent(const QByteArray& jsonBytes);

signals:
    void stateChanged();
    void logAppended(const QStringList& lines);
    void logCleared();
    void promptRequested(const QVariantMap& prompt);
    void toastRequested(const QString& message, bool isError);

private:
    void* m_rustCtx;
    RustDispatchFn m_dispatchFn;
    QVariantMap m_state;
    QString m_fontSans;
    QString m_fontMono;
};

extern "C" {
void geoflow_qt_push_event(void* bridge_ptr, const char* ptr, size_t len);
int geoflow_qt_run_app(
    const char* qrc_entry_url,
    bool smoke_test,
    void* rust_ctx,
    RustDispatchFn dispatch_fn,
    BridgeReadyFn ready_fn
);
}
