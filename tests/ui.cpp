#include "dialogs.hpp"
#include "gallery.hpp"
#include <QtTest>

class UiTest : public QObject {
    Q_OBJECT
    static QByteArray theme() {
        QFile f(qEnvironmentVariable("XDG_CONFIG_HOME") + "/example/theme");
        if (!f.open(QIODevice::ReadOnly))
            return {};
        return f.readAll().trimmed();
    }
  private slots:
    void createOverlay() {
        QTimer::singleShot(0, [] {
            auto modal = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!modal)
                return;
            auto overlay = modal->findChild<QCheckBox *>("overlay");
            auto name = modal->findChild<QLineEdit *>("profileName");
            auto files = modal->findChild<QListWidget *>();
            if (!overlay || !files || !name) {
                modal->reject();
                return;
            }
            name->setText("Custom");
            files->addItem("kitty");
            overlay->click();
            modal->accept();
        });
        auto args =
            Dialogs::save(nullptr, {{"desktops", QJsonArray{"generic", "i3"}}, {"detected", "i3"}});
        QVERIFY(args.contains("--overlay"));
        QCOMPARE(args.value(args.indexOf("--wm") + 1), "generic");
        QCOMPARE(args.last(), "kitty");
    }

    void previewMigration() {
        QString summary;
        QTimer::singleShot(0, [&summary] {
            auto modal = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!modal)
                return;
            if (auto info = modal->findChild<QPlainTextEdit *>())
                summary = info->toPlainText();
            modal->reject();
        });
        const Row report{{"profiles", QJsonArray{"Old", "Night"}},
                         {"current", "Old"},
                         {"dirty", QJsonArray{"fish/config.fish"}},
                         {"undo_backup", "pre-migration-undo"}};
        QVERIFY(!Dialogs::migration(nullptr, report));
        QVERIFY(summary.contains("Night") && summary.contains("fish/config.fish"));
        QVERIFY(summary.contains("pre-migration-undo"));
    }

    void browseAndSwitch() {
        Gallery w("Dark");
        QSignalSpy ready(&w, &Gallery::loaded);
        w.resize(720, 470);
        w.show();
        QTRY_COMPARE(ready.count(), 1);
        auto list = w.findChild<QListWidget *>("profiles");
        auto query = w.findChild<QLineEdit *>("search");
        auto star = w.findChild<QPushButton *>("favorite");
        auto filter = w.findChild<QPushButton *>("favoritesOnly");
        auto undo = w.findChild<QPushButton *>("undo");
        QVERIFY(list && query && star && filter && undo);
        QCOMPARE(list->count(), 3);
        QCOMPARE(theme(), "Light");
        query->setText("dark");
        QCOMPARE(list->count(), 1);
        query->clear();
        list->setFocus();
        QTest::keyClick(list, Qt::Key_Right);
        QCOMPARE(list->currentRow(), 1);
        QTest::keyClick(list, Qt::Key_Left);
        QCOMPARE(list->currentRow(), 0);
        star->click();
        QTRY_COMPARE(ready.count(), 2);
        filter->click();
        QCOMPARE(list->count(), 1);
        filter->click();
        QCOMPARE(theme(), "Light");

        // Drive the real review dialog while its modal event loop is active.
        QTimer timer;
        int confirmed = 0;
        connect(&timer, &QTimer::timeout, &w, [&]() {
            auto modal = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!modal)
                return;
            auto buttons = modal->findChild<QDialogButtonBox *>();
            if (!buttons) {
                modal->reject();
                return;
            }
            auto ok = buttons->button(QDialogButtonBox::Ok);
            if (!ok || !ok->isEnabled()) {
                modal->reject();
                return;
            }
            ++confirmed;
            ok->click();
        });
        timer.start(20);
        list->setFocus();
        QTest::keyClick(list, Qt::Key_Return);
        QTRY_COMPARE_WITH_TIMEOUT(ready.count(), 3, 6000);
        QCOMPARE(confirmed, 1);
        QCOMPARE(theme(), "Dark");
        QVERIFY(undo->isEnabled());
        undo->click();
        QTRY_COMPARE_WITH_TIMEOUT(ready.count(), 4, 6000);
        QCOMPARE(confirmed, 2);
        QCOMPARE(theme(), "Light");
        auto clear = w.findChild<QAction *>("clearOverlay");
        QVERIFY(clear && !clear->isEnabled());
        auto readAccent = [] {
            QFile f(qEnvironmentVariable("XDG_CONFIG_HOME") + "/accent");
            if (!f.open(QIODevice::ReadOnly))
                return QByteArray();
            return f.readAll().trimmed();
        };
        query->setText("Tint");
        QCOMPARE(list->count(), 1);
        QCOMPARE(list->currentItem()->text(), "Tint");
        w.activateWindow();
        list->setFocus();
        QTRY_VERIFY_WITH_TIMEOUT(list->hasFocus(), 1500);
        QTest::keyClick(list, Qt::Key_Return);
        QTRY_COMPARE_WITH_TIMEOUT(ready.count(), 5, 6000);
        QVERIFY(clear->isEnabled());
        QCOMPARE(theme(), "Light");
        QCOMPARE(readAccent(), "mint");
        auto status = w.findChild<QLabel *>("status");
        QVERIFY(status && status->toolTip().contains("Light") &&
                status->toolTip().contains("Tint"));
        clear->trigger();
        QTRY_COMPARE_WITH_TIMEOUT(ready.count(), 6, 6000);
        QCOMPARE(confirmed, 4);
        QCOMPARE(theme(), "Light");
        QCOMPARE(readAccent(), "blue");
        QVERIFY(!clear->isEnabled());
        timer.stop();

        auto check = w.findChild<QAction *>("checkIntegrity");
        QVERIFY(check);
        QString integrity;
        QTimer readReport;
        connect(&readReport, &QTimer::timeout, &w, [&]() {
            auto modal = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!modal)
                return;
            if (auto info = modal->findChild<QPlainTextEdit *>())
                integrity = info->toPlainText();
            modal->accept();
        });
        readReport.start(20);
        check->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(!integrity.isEmpty(), 3000);
        readReport.stop();
        QVERIFY(integrity.contains("Profiles · 3") && integrity.contains("Backups · 0"));
        for (auto *button : w.findChildren<QPushButton *>()) {
            if (button->accessibleName() == "Community") {
                button->click();
                break;
            }
        }
        QTRY_COMPARE(ready.count(), 7);
        QVERIFY(list->count() >= 3);
        QCOMPARE(theme(), "Light");
    }
};
QTEST_MAIN(UiTest)
#include "ui.moc"
