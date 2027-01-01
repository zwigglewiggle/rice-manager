#include "gallery.hpp"
#include "dialogs.hpp"

Row Gallery::row() const {
    return list->currentItem() ? list->currentItem()->data(Qt::UserRole).toJsonObject() : Row{};
}

Gallery::Gallery(const QString &target) {
    setup();
    switchTab(qEnvironmentVariable("RICE_TAB") == "community");
    load(target);
}

void Gallery::handleError(const QString &msg) {
    if (qEnvironmentVariableIsSet("RICE_RENDER")) {
        qWarning().noquote() << msg;
        QCoreApplication::exit(1);
        return;
    }
    Dialogs::report(this, tr("Rice Manager · Error"), msg);
}

void Gallery::invoke(const QStringList &args, Done onSuccess, bool readOnly) {
    if (busy || args.isEmpty())
        return;
    busy = true;
    setEnabled(false);
    status->setText(tr("Working…"));
    auto job = new QProcess(this);
    auto end = [this, job] {
        job->deleteLater();
        if (isHidden())
            show();
        busy = false;
        setEnabled(true);
        fitLabels();
    };
    connect(job, &QProcess::errorOccurred, this, [this, end, job](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) {
            end();
            handleError(job->errorString());
        }
    });
    connect(
        job, &QProcess::finished, this,
        [this, onSuccess, job, end](int code, QProcess::ExitStatus exit) {
            const auto err = QString::fromUtf8(job->readAllStandardError()).trimmed();
            auto out = job->readAllStandardOutput();
            end();
            if (code != 0 || exit != QProcess::NormalExit) {
                handleError(
                    err.isEmpty()
                        ? tr("The operation stopped. Check the store and run recovery if needed.")
                        : err);
                if (!qEnvironmentVariableIsSet("RICE_RENDER") &&
                    job->arguments().value(0) != "catalog")
                    load(str(row(), "name"));
                return;
            }
            if (!err.isEmpty() && !qEnvironmentVariableIsSet("RICE_RENDER"))
                Dialogs::report(this, tr("Warnings"), err);
            onSuccess(out);
        });
    // Never terminate a write transaction from a UI timeout.
    if (readOnly)
        QTimer::singleShot(60000, job, [job] {
            if (job->state() != QProcess::NotRunning)
                job->kill();
        });
    job->start(QCoreApplication::applicationDirPath() + "/rice-manager", args);
}

void Gallery::mutate(const QStringList &args, const QString &target) {
    invoke(args, [this, target, operation = args.value(0)](const QByteArray &output) {
        if (operation == "schedule") {
            QMessageBox message(QMessageBox::Information, tr("Day and night"),
                                tr("Timer enabled. Add this command to your desktop’s autostart "
                                   "so the timer can reach the current session after login."),
                                QMessageBox::Ok, this);
            message.setInformativeText("rice-manager session-ready");
            message.setTextFormat(Qt::PlainText);
            message.setTextInteractionFlags(Qt::TextSelectableByMouse |
                                            Qt::TextSelectableByKeyboard);
            message.exec();
        }
        if (operation == "migrate" || operation == "recover")
            Dialogs::report(this,
                            operation == "migrate" ? tr("Migration report") : tr("Recovery report"),
                            QString::fromUtf8(output));
        switchTab(false);
        query->clear();
        filter->setChecked(false);
        load(target);
    });
}

void Gallery::switchTab(bool community) {
    discover->setChecked(community);
    local->setChecked(!community);
    filter->setVisible(!community);
    query->clear();
}

void Gallery::load(const QString &target) {
    invoke(
        {"catalog"},
        [this, target](const QByteArray &content) {
            catalog = QJsonDocument::fromJson(content).object();
            if (!catalog["items"].isArray()) {
                handleError(tr("Invalid catalog response"));
                return;
            }
            active = str(catalog, "current");
            const auto timer = catalog["schedule"].toObject();
            const auto name = scheduleNotice->fontMetrics().elidedText(active, Qt::ElideRight, 230);
            const auto notice = str(timer, "status") == "overlay"
                                    ? tr("Timer paused · Overlay “%1” is active.").arg(name)
                                    : Dialogs::timerNotice(timer);
            scheduleNotice->setText(notice);
            scheduleNotice->setVisible(!notice.isEmpty());
            undo->setEnabled(catalog["undo"].toBool() && !catalog["pending"].toBool());
            saveFull->setVisible(str(catalog, "detected") == "hyprland");
            clearOverlay->setEnabled(catalog["overlay"].toBool() && !catalog["pending"].toBool());
            recover->setVisible(catalog["pending"].toBool());
            migrate->setVisible(catalog["migration_available"].toBool());
            auto showItems = [this, target](const QJsonArray &items) {
                rows = items;
                fitLabels();
                rebuild(target.isEmpty() ? active : target);
                list->setFocus();
                emit loaded();
            };
            if (discover->isChecked()) {
                invoke(
                    {"community", "--json"},
                    [showItems](const QByteArray &c) {
                        showItems(QJsonDocument::fromJson(c).array());
                    },
                    true);
            } else
                showItems(catalog["items"].toArray());
        },
        true);
}

void Gallery::rebuild(const QString &target) {
    QSignalBlocker block(list);
    list->clear();
    int select = 0;
    for (const auto item : rows) {
        Row r = item.toObject();
        const auto n = str(r, "name");
        if (local->isChecked() && filter->isChecked() && !r["fav"].toBool())
            continue;
        auto kind = r["overlay"].toBool() ? tr("Overlay") : QString();
        if (!(n + " " + str(r, "detail") + " " + str(r, "wm") + " " + kind)
                 .contains(query->text().trimmed(), Qt::CaseInsensitive))
            continue;
        if (n == target)
            select = list->count();
        QPixmap thumb = scene(r, 172);
        QIcon icon(thumb);
        icon.addPixmap(thumb, QIcon::Selected);
        auto it = new QListWidgetItem(icon, n + (r["fav"].toBool() ? "  ★" : ""), list);
        it->setSizeHint({215, height() < 510 ? 50 : 62});
        it->setData(Qt::UserRole, r);
        it->setToolTip(n + "  ·  " + (kind.isEmpty() ? str(r, "detail") : kind));
        if (local->isChecked() && n == active)
            it->setForeground(QColor("#a3e6c6"));
    }
    if (list->count())
        list->setCurrentRow(select);
    count->setText(tr("Profiles  /  %1").arg(list->count()));
    updateView();
}

void Gallery::updateView() {
    Row r = row();
    const bool valid = !r.isEmpty(), community = discover->isChecked();
    panel->setVisible(valid);
    welcome->setVisible(!valid);
    if (!valid) {
        hint->setText(
            !rows.isEmpty()
                ? tr("No matches. Try a different search or clear the favorites filter.")
            : community
                ? tr("No community bundles found. Install the community folder or add a local "
                     "bundle.")
                : tr("Save your current setup first. Choose configuration files, a desktop and an "
                     "optional screenshot. You can also import a reviewed community profile."));
        return;
    }
    star->setVisible(!community);
    more->setVisible(!community);
    wall->setVisible(!str(r, "photo").isEmpty() || !str(r, "wall").isEmpty());
    wall->setText(str(r, "photo").isEmpty() ? tr("Wallpaper") : tr("Simulation"));
    star->setText(r["fav"].toBool() ? "★" : "☆");
    const auto name = str(r, "name");
    title->setText(name);
    QTimer::singleShot(0, this, [this] { fitLabels(); });
    title->setToolTip(name);
    auto missing = strings(r["missing"]);
    apply->setEnabled(community || (missing.isEmpty() && !catalog["pending"].toBool()));
    QString caption = tr("Apply profile");
    if (community)
        caption = tr("Review and import…");
    else if (name == active)
        caption = tr("Reapply");
    else if (r["overlay"].toBool())
        caption = catalog["overlay"].toBool() ? tr("Replace overlay") : tr("Apply overlay");
    apply->setText(caption);
    apply->setAccessibleName(caption);
    bool simple = wall->isChecked() && !wall->isHidden();
    bool imageOnly = simple && str(r, "photo").isEmpty();
    if (simple)
        r["photo"] = "";
    art->showRow(r, imageOnly);
    bool simulated = str(r, "photo").isEmpty();
    auto info =
        community
            ? tr("Community  ·  %1 files  ·  %2").arg(r["files"].toArray().size()).arg(str(r, "wm"))
            : str(r, "detail");
    info.replace("files only", tr("files only"));
    if (r["overlay"].toBool())
        info = tr("Overlay") + "  ·  " + info;
    detail->setText(info);
    detail->setToolTip(info);
    QString label = r["palette"].toArray().isEmpty() ? tr("Simulation with sample colors")
                                                     : tr("Simulation with profile colors");
    if (imageOnly)
        label = tr("Wallpaper");
    if (!simulated)
        label = tr("Saved screenshot");
    const QString dimensions = resolutionHint(r, screen()->size() * screen()->devicePixelRatio());
    if (!dimensions.isEmpty())
        label += "  ·  " + dimensions;
    sub->setText(missing.isEmpty() ? label : tr("Missing: %1").arg(missing.join(", ")));
    sub->setToolTip(sub->text());
    tones->setVisible(!r["palette"].toArray().isEmpty());
    QPixmap pal(166, 28);
    pal.fill(Qt::transparent);
    QPainter p(&pal);
    p.setRenderHint(QPainter::Antialiasing);
    QStringList colors;
    for (int i = 0; i < 6; i++) {
        QColor c = color(r, i);
        colors << c.name();
        p.setBrush(c);
        p.setPen(QColor("#6b7182"));
        p.drawRoundedRect(1 + 28 * i, 2, 23, 23, 7, 7);
    }
    p.end();
    tones->setPixmap(pal);
    tones->setToolTip(colors.join("  "));
    fitLabels();
}

void Gallery::fitLabels() {
    auto display = active.isEmpty() ? tr("No active profile") : tr("Active  ·  %1").arg(active);
    if (catalog["overlay"].toBool()) {
        const auto base = str(catalog, "base_profile");
        display = base.isEmpty() ? tr("Overlay  ·  %1").arg(active)
                                 : tr("Active  ·  %1 + %2").arg(base, active);
    }
    status->setVisible(width() >= 820);
    status->setToolTip(display);
    if (!busy)
        status->setText(
            status->fontMetrics().elidedText(display, Qt::ElideRight, qMax(90, width() - 645)));
    list->setIconSize(width() < 840 ? QSize(54, 31) : QSize(72, 41));
    tones->setVisible(width() >= 825 && !row()["palette"].toArray().isEmpty());
    if (!title->toolTip().isEmpty())
        title->setText(title->fontMetrics().elidedText(title->toolTip(), Qt::ElideRight,
                                                       qMax(100, title->width())));
}
void Gallery::resizeEvent(QResizeEvent *event) {
    QWidget::resizeEvent(event);
    QTimer::singleShot(0, this, [this] { fitLabels(); });
}
void Gallery::moveBy(int i) {
    if (list->count())
        list->setCurrentRow((list->currentRow() + list->count() + i) % list->count());
}
void Gallery::closeEvent(QCloseEvent *e) {
    if (busy)
        e->ignore();
    else
        e->accept();
}

void Gallery::action(const QStringList &args) {
    QStringList plan{"plan", "--json"};
    if (args.first() == "use")
        plan << args.at(1);
    else if (args.first() == "restore")
        plan << "--restore" << args.at(1);
    else
        plan << "--" + args.first();
    invoke(
        plan,
        [this, args](const QByteArray &data) {
            auto report = QJsonDocument::fromJson(data).object();
            if (!report["files"].isArray()) {
                handleError(tr("Invalid plan"));
                return;
            }
            auto command = Dialogs::plan(this, report, args);
            if (!command.isEmpty())
                mutate(command << "--reviewed" << str(report, "id"));
        },
        true);
}

void Gallery::save() {
    QStringList args = Dialogs::save(this, catalog);
    if (args.isEmpty())
        return;
    if (args.contains("--capture")) {
        hide();
        QTimer::singleShot(450, this, [this, args] {
            invoke(args, [this, args](const QByteArray &) {
                switchTab(false);
                load(args[1]);
            });
        });
    } else
        mutate(args, args[1]);
}

void Gallery::importBundle(QString folder) {
    if (folder.isEmpty())
        folder =
            QFileDialog::getExistingDirectory(this, tr("Select a folder containing rice.toml"));
    if (folder.isEmpty())
        return;
    invoke(
        {"inspect", folder, "--json"},
        [this, folder](const QByteArray &out) {
            auto r = QJsonDocument::fromJson(out).object();
            if (str(r, "id").isEmpty() || !Dialogs::review(this, r))
                return;
            auto name = QInputDialog::getText(this, tr("Import"), tr("Profile name"),
                                              QLineEdit::Normal, str(r, "name"))
                            .trimmed();
            if (!name.isEmpty())
                mutate({"import", folder, "--name", name, "--reviewed", str(r, "id")}, name);
        },
        true);
}

void Gallery::exportBundle() {
    const auto item = row();
    if (item.isEmpty())
        return;
    const auto name = str(item, "name");
    QStringList selected;
    if (item["imported"].toBool()) {
        QDialog d(this);
        d.setWindowTitle(tr("Select files to share"));
        d.resize(560, 420);
        auto layout = new QVBoxLayout(&d);
        auto files = new QListWidget;
        layout->addWidget(files);
        files->addItems(strings(item["files"]));
        files->setSelectionMode(QAbstractItemView::ExtendedSelection);
        auto ok = new QPushButton(tr("Continue"));
        layout->addWidget(ok);
        connect(ok, &QPushButton::clicked, &d, &QDialog::accept);
        if (!d.exec())
            return;
        for (auto f : files->selectedItems())
            selected << "--file" << f->text();
        if (selected.isEmpty())
            return;
    }
    auto dir = QFileDialog::getExistingDirectory(this, tr("Select destination directory"));
    if (dir.isEmpty())
        return;
    auto folder = QDir(dir).filePath(name);
    QStringList args{"export", name, folder};
    args += selected;
    invoke(
        args + QStringList{"--dry-run", "--json"},
        [this, args, folder](const QByteArray &out) {
            auto review = QJsonDocument::fromJson(out).object();
            if (!review["files"].isArray() || !Dialogs::review(this, review, true))
                return;
            invoke(args + QStringList{"--reviewed", str(review, "id")},
                   [this, folder](const QByteArray &) {
                       QMessageBox::information(this, tr("Export"), tr("Saved in %1").arg(folder));
                   });
        },
        true);
}
