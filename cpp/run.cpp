#include "piduf/cpp/run.h"
#include "piduf/src/entry.cxx.h"

#include <QtGui/QIcon>
#include <QtGui/QImage>
#include <QtQml/QQmlApplicationEngine>
#include <QtQuick/QQuickImageProvider>
#include <QtQuick/QQuickWindow>
#include <QtCore/QTimer>
#include <QtNetwork/QLocalServer>
#include <QtNetwork/QLocalSocket>
#include <QtWidgets/QApplication>

#include <cstring>

class Pages : public QQuickImageProvider {
public:
    Pages() : QQuickImageProvider(QQuickImageProvider::Image, QQmlImageProviderBase::ForceAsynchronousImageLoading) {}

    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override
    {
        const QByteArray key = id.toUtf8();
        const auto page = render_page(::rust::Str(key.constData(), static_cast<std::size_t>(key.size())), requested.width() > 0 ? requested.width() : 800);
        if (page.data.empty()) {
            return QImage();
        }
        QImage image(page.width, page.height, QImage::Format_RGB32);
        for (int y = 0; y < page.height; ++y) {
            std::memcpy(image.scanLine(y), page.data.data() + static_cast<std::size_t>(y) * page.width * 4, static_cast<std::size_t>(page.width) * 4);
        }
        if (size) {
            *size = image.size();
        }
        return image;
    }
};

::std::int32_t run_app()
{
    static int argc = 1;
    static char name[] = "piduf";
    static char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("piduf"));
    QApplication::setOrganizationName(QStringLiteral("piduf"));
    QApplication::setApplicationDisplayName(QStringLiteral("Piduf"));
    QApplication::setDesktopFileName(QStringLiteral("piduf"));
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/piduf/icons/piduf.svg")));

    // A PDF opened from another program becomes a tab in the window that is already open.
    const bool testing = qEnvironmentVariableIsSet("PIDUF_SHOT");
    const QString serverName = QStringLiteral("piduf");
    QLocalServer server;
    if (!testing) {
        QLocalSocket probe;
        probe.connectToServer(serverName);
        if (probe.waitForConnected(300)) {
            const auto files = startup_files();
            probe.write(files.data(), static_cast<qint64>(files.size()));
            probe.write("\n");
            probe.waitForBytesWritten(1000);
            return 0;
        }
        QLocalServer::removeServer(serverName);
        server.setSocketOptions(QLocalServer::UserAccessOption);
        server.listen(serverName);
    }

    QQmlApplicationEngine engine;
    engine.addImageProvider(QStringLiteral("pdf"), new Pages);
    engine.load(QUrl(QStringLiteral("qrc:/qt/qml/piduf/qml/Main.qml")));
    if (engine.rootObjects().isEmpty()) {
        qCritical("piduf: the window could not be loaded");
        return 1;
    }
    QObject *window = engine.rootObjects().constFirst();
    QObject::connect(&server, &QLocalServer::newConnection, window, [&server, window]() {
        while (QLocalSocket *client = server.nextPendingConnection()) {
            const auto read = [client, window]() {
                while (client->canReadLine()) {
                    QMetaObject::invokeMethod(window, "openMany", Q_ARG(QVariant, QString::fromUtf8(client->readLine())));
                }
            };
            QObject::connect(client, &QLocalSocket::readyRead, window, read);
            QObject::connect(client, &QLocalSocket::disconnected, client, &QObject::deleteLater);
            read();
        }
    });
    // PIDUF_SHOT=<file> saves the window and quits; PIDUF_VIEW picks the screen. Used by the tests.
    const QString shot = qEnvironmentVariable("PIDUF_SHOT");
    if (!shot.isEmpty()) {
        QObject *root = engine.rootObjects().constFirst();
        QTimer::singleShot(700, root, [root]() { QMetaObject::invokeMethod(root, "demo", Q_ARG(QVariant, qEnvironmentVariable("PIDUF_VIEW"))); });
        QTimer::singleShot(3000, root, [root, shot]() {
            qobject_cast<QQuickWindow *>(root)->grabWindow().save(shot);
            QCoreApplication::quit();
        });
    }
    return app.exec();
}
