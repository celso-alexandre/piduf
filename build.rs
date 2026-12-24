use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("piduf"))
        .file("src/bridge.rs")
        .file("src/entry.rs")
        .qt_module("Widgets")
        .qt_module("Quick")
        .qt_module("DBus")
        .cpp_file("cpp/run.cpp")
        .include_prefix("piduf")
        // Plain resources, not qml_files: compiled QML ties the program to one Qt minor version.
        .qrc_resources([
            "icons/piduf.svg",
            "qml/Btn.qml",
            "qml/Glass.qml",
            "qml/Icon.qml",
            "qml/Main.qml",
            "qml/PageStrip.qml",
            "qml/Pick.qml",
            "qml/PrintView.qml",
            "qml/QueueView.qml",
            "qml/ReaderView.qml",
            "qml/TestView.qml",
            "qml/Theme.qml",
            "qml/qmldir",
        ])
        .build();
    for lib in ["Qt6Widgets", "Qt6Quick", "Qt6DBus", "cairo", "gio-2.0", "gobject-2.0", "glib-2.0", "cups"] {
        println!("cargo:rustc-link-arg=-l{lib}");
    }
    // The runtime library is installed everywhere Okular is; the -devel symlink is not.
    println!("cargo:rustc-link-arg=/usr/lib64/libpoppler-glib.so.8");
}
