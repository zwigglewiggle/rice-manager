#pragma once
#include "preview.hpp"
#include <functional>
class Gallery final : public QWidget {
    Q_OBJECT
  public:
    explicit Gallery(const QString &target);
  signals:
    void loaded();

  private:
    using Done = std::function<void(const QByteArray &)>;
    QListWidget *list = new QListWidget;
    QLineEdit *query = new QLineEdit;
    QLabel *title = new QLabel, *detail = new QLabel, *sub = new QLabel, *status = new QLabel,
           *count = new QLabel, *tones = new QLabel, *hint = new QLabel;
    QPushButton *apply = new QPushButton, *star = new QPushButton, *filter = new QPushButton,
                *undo = new QPushButton, *wall = new QPushButton, *tools = new QPushButton,
                *more = new QPushButton, *create = new QPushButton, *local = new QPushButton,
                *scheduleNotice = new QPushButton, *discover = new QPushButton,
                *migrate = new QPushButton, *recover = new QPushButton;
    QAction *clearOverlay = nullptr, *saveFull = nullptr;
    QWidget *panel = new QWidget, *welcome = new QWidget;
    Preview *art = new Preview;
    Row catalog;
    QJsonArray rows;
    QString active;
    bool busy = false;
    Row row() const;
    void invoke(const QStringList &args, Done onSuccess, bool readOnly = false);
    void mutate(const QStringList &args, const QString &target = {});
    void load(const QString &target = {});
    void rebuild(const QString &target = {});
    void updateView();
    void moveBy(int i);
    void handleError(const QString &msg);
    void importBundle(QString folder = {});
    void exportBundle();
    void save();
    void action(const QStringList &args);
    void showMenu();
    void setup();
    void fitLabels();
    void resizeEvent(QResizeEvent *) override;
    void switchTab(bool community);
    void dragEnterEvent(QDragEnterEvent *) override;
    void dropEvent(QDropEvent *) override;
    void closeEvent(QCloseEvent *event) override;
};
