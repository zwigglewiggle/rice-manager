#pragma once
#include <QtWidgets>
using Row = QJsonObject;
inline QString str(const Row &r, const QString &k) {
    return r.value(k).toString();
}
QStringList strings(QJsonValue v);
QColor color(const Row &r, int i);
QPixmap scene(const Row &row, int width, bool plain = false);
QPixmap brandIcon(int size);
QString resolutionHint(const Row &row, const QSize &screen);

class Preview : public QWidget {
    Row row;
    bool plain = false;
    void paintEvent(QPaintEvent *) override;

  public:
    Preview();
    void showRow(const Row &entry, bool original);
};
