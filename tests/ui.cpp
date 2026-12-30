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
        QCOMPARE(list->count(), 2);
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
        timer.stop();

        for (auto *button : w.findChildren<QPushButton *>()) {
            if (button->accessibleName() == "Community") {
                button->click();
                break;
            }
        }
        QTRY_COMPARE(ready.count(), 5);
        QVERIFY(list->count() >= 3);
        QCOMPARE(theme(), "Light");
    }
};
QTEST_MAIN(UiTest)
#include "ui.moc"
