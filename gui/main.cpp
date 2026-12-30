#include "gallery.hpp"

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    if (!QFileInfo(QCoreApplication::applicationDirPath() + "/rice-manager").isExecutable()) {
        qCritical() << "Install rice-manager next to rice-gallery";
        return 1;
    }
    app.setStyle("Fusion");
    QPixmapCache::setCacheLimit(60000);
    QTranslator ui, qt;
    const auto language =
        qEnvironmentVariable("RICE_LANG", QLocale::system().name()).section('_', 0, 0);
    if (ui.load(":/i18n/rice_" + language + ".qm"))
        app.installTranslator(&ui);
    if (qt.load("qtbase_" + language, QLibraryInfo::path(QLibraryInfo::TranslationsPath)))
        app.installTranslator(&qt);
    Gallery gallery(app.arguments().value(1));
    if (qEnvironmentVariableIsSet("RICE_RENDER")) {
        const auto size = qEnvironmentVariable("RICE_SIZE").split('x');
        if (size.size() == 2)
            gallery.resize(size[0].toInt(), size[1].toInt());
        QObject::connect(&gallery, &Gallery::loaded, &app, [&] {
            QTimer::singleShot(100, &gallery, [&] {
                app.exit(gallery.grab().save(qEnvironmentVariable("RICE_RENDER")) ? 0 : 1);
            });
        });
        QTimer::singleShot(65000, &app, [&] { app.exit(1); });
    }
    gallery.show();
    return app.exec();
}
