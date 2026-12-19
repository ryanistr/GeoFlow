use std::env;
use std::path::PathBuf;
use std::process::Command;

fn find_qt_tool(name: &str) -> PathBuf {
    if cfg!(windows) {
        return PathBuf::from(env::var_os("QT_ROOT_DIR").expect("Set QT_ROOT_DIR"))
            .join("bin")
            .join(format!("{name}.exe"));
    }
    for dir in ["/usr/lib/qt6/libexec", "/usr/lib/qt6", "/usr/bin"] {
        let p = PathBuf::from(dir).join(name);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(name)
}

fn main() {
    println!("cargo:rerun-if-env-changed=QT_ROOT_DIR");
    println!("cargo:rerun-if-changed=cpp/qt_bridge.h");
    println!("cargo:rerun-if-changed=cpp/qt_bridge.cpp");
    println!("cargo:rerun-if-changed=geoflow.qrc");
    println!("cargo:rerun-if-changed=qml/");

    let mut include_paths = Vec::new();
    let mut defines = Vec::new();
    for lib in [
        "Qt6QuickControls2",
        "Qt6Quick",
        "Qt6Qml",
        "Qt6Widgets",
        "Qt6Gui",
        "Qt6Core",
    ] {
        if cfg!(windows) {
            let qt = PathBuf::from(env::var_os("QT_ROOT_DIR").expect("Set QT_ROOT_DIR"));
            println!(
                "cargo:rustc-link-search=native={}",
                qt.join("lib").display()
            );
            println!("cargo:rustc-link-lib=dylib={lib}");
            include_paths.push(qt.join("include"));
            include_paths.push(qt.join("include").join(lib.replace("Qt6", "Qt")));
            continue;
        }
        let probed = pkg_config::Config::new()
            .probe(lib)
            .unwrap_or_else(|e| panic!("pkg-config failed for {lib}: {e}"));
        for p in probed.include_paths {
            if !include_paths.contains(&p) {
                include_paths.push(p);
            }
        }
        for d in probed.defines {
            if !defines.contains(&d) {
                defines.push(d);
            }
        }
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let moc = find_qt_tool("moc");
    let rcc = find_qt_tool("rcc");

    let moc_cpp = out_dir.join("moc_qt_bridge.cpp");
    let status = Command::new(&moc)
        .args(["cpp/qt_bridge.h", "-o"])
        .arg(&moc_cpp)
        .status()
        .expect("failed to execute Qt6 moc");
    assert!(status.success(), "Qt6 moc failed");

    let qrc_cpp = out_dir.join("qrc_geoflow.cpp");
    let status = Command::new(&rcc)
        .args(["--name", "geoflow", "geoflow.qrc", "-o"])
        .arg(&qrc_cpp)
        .status()
        .expect("failed to execute Qt6 rcc");
    assert!(status.success(), "Qt6 rcc failed");

    let mut build = cc::Build::new();
    if cfg!(windows) {
        build
            .flag("/std:c++17")
            .flag("/utf-8")
            .flag("/permissive-")
            .flag("/Zc:__cplusplus")
            .define("NOMINMAX", None);
    }
    build
        .cpp(true)
        .flag_if_supported("-std=c++17")
        .flag_if_supported("-fPIC")
        .include("cpp")
        .file("cpp/qt_bridge.cpp")
        .file(&moc_cpp)
        .file(&qrc_cpp);

    for inc in &include_paths {
        build.include(inc);
    }
    for (k, v) in &defines {
        match v {
            Some(val) => {
                build.define(k, Some(val.as_str()));
            }
            None => {
                build.define(k, None);
            }
        }
    }
    build.compile("geoflow_qt_bridge");
}
