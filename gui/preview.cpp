#include "preview.hpp"

QStringList strings(QJsonValue v) {
    QStringList out;
    for (const auto item : v.toArray())
        out << item.toString();
    return out;
}

QColor color(const Row &r, int i) {
    static const char *defaults[] = {"#202333", "#e6ebf7", "#92dbcb",
                                     "#d2c2fb", "#8bc2fc", "#ffa588"};
    auto c = QColor(r["palette"].toArray().at(i).toString());
    return c.isValid() ? c : QColor(defaults[i]);
}

static QPixmap picture(const QString &path, int w) {
    if (path.isEmpty())
        return {};
    const QFileInfo file(path);
    if (!file.isFile() || file.isSymLink() || file.size() > 32 * 1024 * 1024)
        return {};
    QString key = path + ":" + QString::number(w) + ":" +
                  QString::number(file.lastModified().toMSecsSinceEpoch());
    QPixmap pm;
    if (QPixmapCache::find(key, &pm))
        return pm;
    QImageReader reader(path);
    reader.setAutoTransform(true);
    reader.setDecideFormatFromContent(true);
    const auto fmt = reader.format().toLower();
    if (!QList<QByteArray>{"jpeg", "png", "webp", "bmp", "gif"}.contains(fmt))
        return {};
    QSize s = reader.size();
    if (!s.isValid() || s.width() == 0 || s.height() == 0 ||
        qint64(s.width()) * s.height() > 100000000)
        return {};
    if (s.width() > w || s.height() > w)
        reader.setScaledSize(s.scaled(w, w, Qt::KeepAspectRatio));
    pm = QPixmap::fromImage(reader.read());
    QPixmapCache::insert(key, pm);
    return pm;
}

QString resolutionHint(const Row &row, const QSize &screen) {
    const auto wall = str(row, "wall");
    if (wall.isEmpty())
        return {};
    QImageReader reader(wall);
    reader.setDecideFormatFromContent(true);
    const auto r = reader.size();
    if (!r.isValid())
        return {};
    auto dimensions = [](QSize s) { return QString("%1 × %2").arg(s.width()).arg(s.height()); };
    QString text = dimensions(r);
    if (r.width() < screen.width() || r.height() < screen.height())
        text += QObject::tr(" · enlarged to fill %1").arg(dimensions(screen));
    if (qAbs(double(r.width()) / qMax(1, r.height()) -
             double(screen.width()) / qMax(1, screen.height())) > 0.04)
        text += QObject::tr(" · edges cropped in fill mode");
    return text;
}

QPixmap brandIcon(int size) {
    QPixmap pm(size, size);
    pm.fill(Qt::transparent);
    QPainter p(&pm);
    p.setRenderHint(QPainter::Antialiasing);
    p.scale(size / 40., size / 40.);
    p.setPen(Qt::NoPen);
    for (int i = 2; i >= 0; --i) {
        p.setBrush(QColor(QList<QString>{"#aae8d3", "#61b7b2", "#447c91"}[i]));
        p.drawPolygon(QPolygonF{
            {2., 13. + 7 * i}, {20., 3. + 7 * i}, {38., 13. + 7 * i}, {20., 23. + 7 * i}});
    }
    return pm;
}

static void landscape(QPainter &p, const Row &row) {
    auto bg = color(row, 0), mint = color(row, 2), sun = color(row, 3), blue = color(row, 4);
    QLinearGradient g(0, 0, 180, 510);
    g.setColorAt(0, bg);
    g.setColorAt(.74, blue.darker(125));
    g.setColorAt(1, mint);
    p.fillRect(0, 0, 960, 540, g);
    p.setPen(Qt::NoPen);
    for (int i = 0; i < 78; i++) {
        p.setBrush(QColor(255, 255, 255, 50 + (i * 53) % 150));
        double r = 0.6 + (i % 6) * .18;
        p.drawEllipse(QPointF((i * 437 + 20) % 960, (i * 239 + i * i * 7) % 265), r, r);
    }
    QRadialGradient glow(715, 210, 210);
    QColor light = sun;
    light.setAlpha(110);
    glow.setColorAt(0, light);
    light.setAlpha(0);
    glow.setColorAt(1, light);
    p.setBrush(glow);
    p.drawEllipse(QPointF(715, 210), 210, 210);
    p.setBrush(sun);
    p.drawEllipse(QPointF(715, 210), 72, 72);
    for (int i = 0; i < 4; i++) {
        QPainterPath ridge;
        ridge.moveTo(0, 540);
        double h = 235 + i * 69;
        for (int x = 0; x <= 960; x += 4) {
            double y = h + qSin(x * .009 + i * 1.7) * 44 + qSin(x * .022 + i * .5) * 13 +
                       qSin(x * .047) * 3;
            ridge.lineTo(x, y);
        }
        ridge.lineTo(960, 540);
        QColor tone = i == 0 ? blue : bg;
        tone.setAlpha(110 + i * 46);
        p.fillPath(ridge, tone);
    }
}

QPixmap scene(const Row &row, int w, bool plain) {
    QPixmap frame(w, w * 9 / 16);
    frame.fill(color(row, 0));
    QPainter p(&frame);
    p.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
    auto photo = plain ? QPixmap() : picture(str(row, "photo"), 2 * w);
    auto pic = photo.isNull() ? picture(str(row, "wall"), 2 * w) : photo;
    if (!pic.isNull()) {
        QSize target = pic.size().scaled(frame.size(), Qt::KeepAspectRatioByExpanding);
        p.drawPixmap(QRect((w - target.width()) / 2, (frame.height() - target.height()) / 2,
                           target.width(), target.height()),
                     pic);
    }
    if (!photo.isNull())
        return frame;
    p.scale(w / 960., w / 960.);
    if (pic.isNull())
        landscape(p, row);
    if (plain)
        return frame;
    QColor bg = color(row, 0), fg = color(row, 1), ac = color(row, 2);
    auto box = [&](int x, int y, int a, int b, int r, QColor c) {
        p.setPen(Qt::NoPen);
        p.setBrush(c);
        p.drawRoundedRect(QRectF(x, y, a, b), r, r);
    };
    auto label = [&](int x, int y, const QString &t, QColor c, int size = 15) {
        auto font = QFontDatabase::systemFont(QFontDatabase::FixedFont);
        font.setPixelSize(size);
        p.setFont(font);
        p.setPen(c);
        p.drawText(x, y, t);
    };
    QString pos = str(row, "pos");
    if (pos == "left") {
        box(0, 0, 35, 540, 0, bg);
        for (int i = 1; i <= 5; i++)
            label(12, 117 + i * 32, QString::number(i), i == 1 ? ac : fg);
        label(8, 490, "10", fg);
        label(8, 508, "42", fg);
    } else if (pos != "none") {
        int m = row["floating"].toBool() ? 10 : 0;
        int y = pos == "bottom" ? m + 490 : 10;
        box(16, y, 928, 35, 12, bg);
        if (row["waffle"].toBool()) {
            for (int i = 0; i < 6; i++)
                box(377 + i * 36, y + 7, 20, 20, 4, color(row, i % 5 + 1));
        } else {
            label(41, y + 23, "1   2   3   4   5", ac);
            label(455, y + 23, "10:42", fg);
        }
        label(796, y + 23, "Wi-Fi    76%", fg, 14);
    }
    if (row["dock"].toBool()) {
        box(352, 482, 256, 47, 19, bg);
        for (int j = 0; j < 6; j++)
            box(367 + j * 40, 492, 26, 26, 8, color(row, 1 + j % 5));
    }
    int x = (pos == "left" ? 36 : 0) + 46 + qBound(0, row["gap"].toInt(), 75), y = 158;
    int r = qBound(0, row["radius"].toInt(12), 34);
    int line = qBound(0, row["border"].toInt(2), 5);
    box(x + 4, y + 12, 407, 238, r, QColor(0, 0, 0, 55));
    box(x, y, 407, 238, r, ac);
    bg.setAlpha(245);
    box(x + line, y + line, 407 - 2 * line, 238 - 2 * line, r, bg);
    for (int i = 0; i < 3; i++)
        box(x + 22 + i * 19, y + 18, 10, 10, 5, color(row, 5 - i));
    label(x + 185, y + 29, "~/", fg);
    label(x + 27, y + 75, "~ $ rice-manager list", fg, 18);
    label(x + 27, y + 117, str(row, "name").left(23), ac, 22);
    label(x + 27, y + 151, str(row, "wm").toUpper(), fg, 15);
    for (int j = 0; j < 5; j++)
        box(x + 27 + j * 47, y + 181, 44, 23, 3, color(row, j + 1));
    return frame;
}

Preview::Preview() {
    setMinimumSize(250, 142);
    setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
}
void Preview::showRow(const Row &entry, bool original) {
    row = entry;
    plain = original;
    update();
}
void Preview::paintEvent(QPaintEvent *) {
    if (row.isEmpty())
        return;
    QSize s = QSize(1600, 900).scaled(size(), Qt::KeepAspectRatio);
    QRect dest(QPoint(0, 0), s);
    dest.moveCenter(rect().center());
    QPainter p(this);
    p.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
    QPainterPath clip;
    clip.addRoundedRect(dest, 14, 14);
    p.setClipPath(clip);
    p.drawPixmap(dest, scene(row, qMin(2400, int(s.width() * devicePixelRatioF())), plain));
}
