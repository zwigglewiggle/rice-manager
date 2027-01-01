#pragma once
#include "preview.hpp"

class Dialogs {
    Q_DECLARE_TR_FUNCTIONS(Dialogs)
  public:
    static QStringList save(QWidget *parent, const Row &catalog);
    static bool confirm(QWidget *parent, const QString &label, const QString &body);
    static bool migration(QWidget *parent, const Row &report);
    static bool review(QWidget *parent, const Row &report, bool exporting = false);
    static QStringList plan(QWidget *parent, const Row &report, QStringList args);
    static void report(QWidget *parent, const QString &title, const QString &text);
    static QString timerNotice(const Row &info);
    static QStringList schedule(QWidget *parent, const Row &catalog);
};
