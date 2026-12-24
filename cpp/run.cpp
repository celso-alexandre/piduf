#include "piduf/cpp/run.h"
#include "piduf/src/entry.cxx.h"

#include <QtGui/QIcon>
#include <QtGui/QMouseEvent>
#include <QtGui/QWheelEvent>
#include <QtGui/QImage>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlComponent>
#include <QtQuick/QQuickImageProvider>
#include <QtQuick/QQuickWindow>
#include <QtCore/QThread>
#include <QtCore/QElapsedTimer>
#include <QtCore/QTimer>
#include <QtCore/QDebug>
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusMessage>
#include <QtDBus/QDBusPendingCallWatcher>
#include <QtDBus/QDBusPendingReply>
#include <QtDBus/QDBusVariant>
#include <QtWidgets/QApplication>

#include <cstring>

class Pages : public QQuickImageProvider {
public:
    Pages() : QQuickImageProvider(QQuickImageProvider::Image, QQmlImageProviderBase::ForceAsynchronousImageLoading) {}

    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override
    {
        // The screen tests draw slowly, to see what the window shows meanwhile.
        static const int slow = qEnvironmentVariableIntValue("PIDUF_SLOW");
        if (slow > 0) {
            QThread::msleep(static_cast<unsigned long>(slow));
        }
        const QByteArray key = id.toUtf8();
        const auto page = render_page(::rust::Str(key.constData(), static_cast<std::size_t>(key.size())), requested.width() > 0 ? requested.width() : 800);
        if (page.data.empty()) {
            return QImage();
        }
        QImage image(page.width, page.height, QImage::Format_RGB32);
        for (int y = 0; y < page.height; ++y) {
            auto *line = reinterpret_cast<QRgb *>(image.scanLine(y));
            std::memcpy(line, page.data.data() + static_cast<std::size_t>(y) * page.width * 4, static_cast<std::size_t>(page.width) * 4);
            // Cairo leaves the fourth byte unset where it draws pictures. Qt sends it to the
            // desktop as transparency, and the picture vanishes from the window.
            for (int x = 0; x < page.width; ++x) {
                line[x] |= 0xff000000;
            }
        }
        if (size) {
            *size = image.size();
        }
        return image;
    }
};

// Asks the desktop whether to avoid motion. Without an answer the window keeps moving.
static void askMotion(QObject *window)
{
    QDBusMessage question = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.portal.Desktop"), QStringLiteral("/org/freedesktop/portal/desktop"), QStringLiteral("org.freedesktop.portal.Settings"), QStringLiteral("ReadOne"));
    question << QStringLiteral("org.freedesktop.appearance") << QStringLiteral("reduced-motion");
    auto *answer = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(question), window);
    QObject::connect(answer, &QDBusPendingCallWatcher::finished, window, [answer, window]() {
        const QDBusPendingReply<QDBusVariant> reply = *answer;
        if (reply.isValid()) {
            window->setProperty("calm", reply.value().variant().toUInt() == 1);
        }
        answer->deleteLater();
    });
}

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

    QQmlApplicationEngine engine;
    engine.addImageProvider(QStringLiteral("pdf"), new Pages);
    engine.load(QUrl(QStringLiteral("qrc:/qt/qml/piduf/qml/Main.qml")));
    if (engine.rootObjects().isEmpty()) {
        qCritical("piduf: the window could not be loaded");
        return 1;
    }
    QObject *window = engine.rootObjects().constFirst();
    askMotion(window);
    QObject::connect(&app, &QGuiApplication::applicationStateChanged, window, [window](Qt::ApplicationState state) {
        if (state == Qt::ApplicationActive) {
            askMotion(window);
        }
    });
    // PIDUF_SHOT=<file> saves the window and quits; PIDUF_VIEW picks the screen. Used by the tests.
    const QString shot = qEnvironmentVariable("PIDUF_SHOT");
    if (!shot.isEmpty()) {
        QObject *root = engine.rootObjects().constFirst();
        const bool zoom = qEnvironmentVariable("PIDUF_VIEW") == QLatin1String("zoom");
        auto *steps = new QTimer(root);
        // First the file, then the view, then the picture once the window has stopped changing.
        QObject::connect(steps, &QTimer::timeout, root, [root, shot, zoom, begun = QElapsedTimer(), still = QElapsedTimer(), last = QImage()]() mutable {
            if (!begun.isValid()) {
                if (root->property("docs").toList().isEmpty()) {
                    return;
                }
                QMetaObject::invokeMethod(root, "demo", Q_ARG(QVariant, qEnvironmentVariable("PIDUF_VIEW")));
                begun.start();
                still.start();
            }
            const QImage now = qobject_cast<QQuickWindow *>(root)->grabWindow();
            if (now != last) {
                last = now;
                still.restart();
            }
            // The views have timers of up to 0.9 s, and some drawings never stop moving.
            if (begun.elapsed() > 2300 || (!zoom && begun.elapsed() > 1300 && still.elapsed() > 450)) {
                now.save(shot);
                QCoreApplication::quit();
            }
        });
        steps->start(50);
        if (zoom) {
            // Real wheel events with Ctrl held, over the word in the sample.
            const auto turn = [root](int delta) {
                auto *window = qobject_cast<QQuickWindow *>(root);
                const QPointF at(420, 320);
                QMouseEvent move(QEvent::MouseMove, at, at, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &move);
                QWheelEvent wheel(at, at, QPoint(), QPoint(0, delta), Qt::NoButton, Qt::ControlModifier, Qt::NoScrollPhase, false);
                QCoreApplication::sendEvent(window, &wheel);
            };
            for (int i = 0; i < 4; ++i) {
                QTimer::singleShot(2300 + i * 60, root, [turn]() { turn(120); });
            }
        }
    }
    // PIDUF_TEST=<file.qml> runs a screen test: "frame" gets the raw colours the window shows at "points()".
    const QString test = qEnvironmentVariable("PIDUF_TEST");
    QTimer frames;
    if (!test.isEmpty()) {
        QQmlComponent component(&engine, QUrl::fromLocalFile(test));
        QObject *steps = component.createWithInitialProperties({{QStringLiteral("win"), QVariant::fromValue(window)}});
        if (!steps) {
            qCritical().noquote() << component.errorString();
            return 1;
        }
        steps->setParent(window);
        QObject::connect(&frames, &QTimer::timeout, steps, [window, steps]() {
            QImage image = qobject_cast<QQuickWindow *>(window)->grabWindow();
            if (image.format() != QImage::Format_RGB32) {
                image.convertTo(QImage::Format_ARGB32_Premultiplied);
            }
            // Asked after the grab, so the points match what was drawn.
            QVariant points;
            QMetaObject::invokeMethod(steps, "points", Q_RETURN_ARG(QVariant, points));
            const qreal scale = image.width() / window->property("width").toReal();
            QVariantList colors;
            for (const QVariant &point : points.toList()) {
                const QPoint at = (point.toPointF() * scale).toPoint();
                colors << (image.rect().contains(at) ? QString::number(reinterpret_cast<const QRgb *>(image.constScanLine(at.y()))[at.x()], 16) : QString());
            }
            QMetaObject::invokeMethod(steps, "frame", Q_ARG(QVariant, colors));
        });
        frames.start(10);
    }
    return app.exec();
}
