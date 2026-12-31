#include "dialogs.hpp"

static QDialogButtonBox *buttons(QDialog &d, QVBoxLayout *layout, const QString &title) {
    auto box = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    box->button(QDialogButtonBox::Ok)->setText(title);
    box->button(QDialogButtonBox::Ok)->setAutoDefault(false);
    box->button(QDialogButtonBox::Cancel)->setDefault(true);
    QObject::connect(box, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(box, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    layout->addWidget(box);
    return box;
}

static QLabel *paragraph(const QString &text) {
    auto l = new QLabel(text);
    l->setWordWrap(true);
    l->setTextFormat(Qt::PlainText);
    return l;
}

bool Dialogs::confirm(QWidget *parent, const QString &title, const QString &body) {
    QMessageBox msg(QMessageBox::Question, title, body, QMessageBox::Yes | QMessageBox::Cancel,
                    parent);
    msg.setTextFormat(Qt::PlainText);
    msg.setDefaultButton(QMessageBox::Cancel);
    return msg.exec() == QMessageBox::Yes;
}

void Dialogs::report(QWidget *parent, const QString &title, const QString &text) {
    QDialog d(parent);
    d.setWindowTitle(title);
    d.resize(720, 460);
    auto layout = new QVBoxLayout(&d);
    auto content = new QPlainTextEdit(text);
    content->setReadOnly(true);
    content->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
    layout->addWidget(content);
    auto close = new QPushButton(tr("Close"));
    layout->addWidget(close, 0, Qt::AlignRight);
    QObject::connect(close, &QPushButton::clicked, &d, &QDialog::accept);
    d.exec();
}

QStringList Dialogs::save(QWidget *parent, const Row &catalog) {
    QDialog d(parent);
    d.setWindowTitle(tr("New profile"));
    d.resize(650, 570);
    auto layout = new QVBoxLayout(&d);
    layout->setSpacing(12);
    auto name = new QLineEdit;
    name->setObjectName("profileName");
    name->setPlaceholderText(tr("Profile name"));
    auto wm = new QComboBox;
    wm->addItems(strings(catalog["desktops"]));
    wm->setCurrentText(str(catalog, "detected"));
    auto top = new QHBoxLayout;
    top->addWidget(name, 2);
    top->addWidget(wm, 1);
    layout->addLayout(top);
    auto overlay = new QCheckBox(tr("Save as an overlay and keep the underlying desktop"));
    overlay->setObjectName("overlay");
    overlay->setToolTip(
        tr("An overlay replaces the previous overlay. Remove it to restore the files underneath."));
    layout->addWidget(overlay);
    QObject::connect(overlay, &QCheckBox::toggled, &d,
                     [wm, detected = str(catalog, "detected")](bool enabled) {
                         if (enabled && wm->currentText() == detected)
                             wm->setCurrentText("generic");
                         else if (!enabled && wm->currentText() == "generic")
                             wm->setCurrentText(detected);
                     });
    auto tabs = new QTabWidget;
    layout->addWidget(tabs, 1);
    auto filesPage = new QWidget;
    auto content = new QVBoxLayout(filesPage);
    tabs->addTab(filesPage, tr("Configuration"));
    auto root = str(catalog, "config");
    content->addWidget(paragraph(
        tr("Choose files or folders in %1. Monitor, workspace and idle settings stay local.")
            .arg(root)));
    auto list = new QListWidget;
    list->setSelectionMode(QAbstractItemView::ExtendedSelection);
    content->addWidget(list, 1);
    auto actions = new QHBoxLayout;
    content->addLayout(actions);
    auto addFiles = new QPushButton(tr("Add files…"));
    auto addDirectory = new QPushButton(tr("Add folder…"));
    auto remove = new QPushButton(tr("Remove"));
    actions->addWidget(addFiles);
    actions->addWidget(addDirectory);
    actions->addStretch();
    actions->addWidget(remove);
    auto excludes = new QLineEdit;
    excludes->setPlaceholderText(tr("Exclude paths, separated by commas"));
    content->addWidget(excludes);
    auto include = [&](const QString &file) {
        if (file.isEmpty())
            return;
        auto rel = QDir(root).relativeFilePath(file);
        if (rel == "." || rel == ".." || rel.startsWith("../") || QFileInfo(file).isSymLink()) {
            QMessageBox::warning(
                &d, "Rice",
                tr("Choose a regular file or subdirectory inside the configuration folder."));
            return;
        }
        if (list->findItems(rel, Qt::MatchExactly).isEmpty())
            list->addItem(rel);
    };
    QObject::connect(addFiles, &QPushButton::clicked, &d, [&] {
        for (auto f : QFileDialog::getOpenFileNames(&d, tr("Select configuration files"), root))
            include(f);
    });
    QObject::connect(addDirectory, &QPushButton::clicked, &d, [&] {
        include(QFileDialog::getExistingDirectory(&d, tr("Select configuration folder"), root));
    });
    QObject::connect(remove, &QPushButton::clicked, &d, [&] { qDeleteAll(list->selectedItems()); });

    auto assets = new QWidget;
    tabs->addTab(assets, tr("Appearance"));
    auto form = new QFormLayout(assets);
    auto choose = [&](const QString &label) {
        auto path = new QLineEdit;
        auto pick = new QPushButton(tr("Browse…"));
        auto line = new QHBoxLayout;
        line->addWidget(path);
        line->addWidget(pick);
        form->addRow(label, line);
        QObject::connect(pick, &QPushButton::clicked, &d, [&d, path, label] {
            auto f = QFileDialog::getOpenFileName(&d, label, QDir::homePath());
            if (!f.isEmpty())
                path->setText(f);
        });
        return path;
    };
    auto wall = choose(tr("Wallpaper"));
    auto backend = new QComboBox;
    backend->addItems(strings(catalog["backends"]));
    form->addRow(tr("Wallpaper service"), backend);
    auto palette = choose(tr("Palette JSON"));
    auto preview = choose(tr("Screenshot"));
    auto capture = new QCheckBox(tr("Capture the screen after closing this dialog"));
    form->addRow(capture);
    form->addRow(paragraph(tr("Screenshots can include private windows. A wallpaper with service "
                              "“none” is used only for the preview.")));
    auto apps = new QWidget;
    tabs->addTab(apps, tr("Applications"));
    auto appLayout = new QVBoxLayout(apps);
    appLayout->addWidget(paragraph(tr("Refresh these applications after a switch. Foot checks "
                                      "configuration for new terminals.")));
    QList<QCheckBox *> reload;
    for (const auto &app : strings(catalog["apps"])) {
        auto box = new QCheckBox(app);
        appLayout->addWidget(box);
        reload << box;
    }
    appLayout->addStretch();
    auto required = new QLineEdit;
    required->setPlaceholderText(tr("Required programs, separated by commas"));
    appLayout->addWidget(required);
    auto controls = buttons(d, layout, tr("Save profile"));
    auto validate = [&] {
        controls->button(QDialogButtonBox::Ok)
            ->setEnabled(!name->text().trimmed().isEmpty() && list->count() > 0);
    };
    QObject::connect(name, &QLineEdit::textChanged, &d, validate);
    QObject::connect(list->model(), &QAbstractItemModel::rowsInserted, &d, validate);
    QObject::connect(list->model(), &QAbstractItemModel::rowsRemoved, &d, validate);
    validate();
    if (!d.exec())
        return {};
    QStringList args{"save", name->text().trimmed(), "--wm", wm->currentText()};
    if (overlay->isChecked())
        args << "--overlay";
    if (!wall->text().isEmpty())
        args << "--wallpaper" << wall->text() << "--backend" << backend->currentText();
    if (!palette->text().isEmpty())
        args << "--palette-file" << palette->text();
    if (capture->isChecked())
        args << "--capture";
    else if (!preview->text().isEmpty())
        args << "--preview" << preview->text();
    for (auto box : reload)
        if (box->isChecked())
            args << "--reload" << box->text();
    for (auto item : excludes->text().split(',', Qt::SkipEmptyParts))
        args << "--exclude" << item.trimmed();
    for (auto item : required->text().split(',', Qt::SkipEmptyParts))
        args << "--require" << item.trimmed();
    args << "--";
    for (int i = 0; i < list->count(); i++)
        args << list->item(i)->text();
    return args;
}

bool Dialogs::migration(QWidget *parent, const Row &report) {
    QDialog d(parent);
    d.setWindowTitle(tr("Review migration"));
    d.resize(640, 464);
    auto layout = new QVBoxLayout(&d);
    layout->addWidget(paragraph(tr("Import your trusted Hyprland collection. Your original "
                                   "profiles and live files stay in place.")));
    auto profiles = strings(report["profiles"]);
    auto dirty = strings(report["dirty"]);
    auto current = str(report, "current");
    auto undo = str(report, "undo_backup");
    QStringList lines;
    if (!current.isEmpty())
        lines << tr("Active profile · %1").arg(current)
              << tr("Backup of live files · pre-migration");
    if (!undo.isEmpty())
        lines << tr("Previous undo step · %1").arg(undo);
    if (!dirty.isEmpty())
        lines << "" << tr("Local edits · %1").arg(dirty.size()) << dirty;
    lines << "" << tr("Profiles · %1").arg(profiles.size()) << profiles;
    auto info = new QPlainTextEdit(lines.join("\n").trimmed());
    info->setReadOnly(true);
    layout->addWidget(info, 1);
    if (!dirty.isEmpty())
        layout->addWidget(
            paragraph(tr("After migration, compare the active profile with your files. Update the "
                         "profile to keep your edits before switching.")));
    buttons(d, layout, tr("Migrate profiles"));
    return d.exec() == QDialog::Accepted;
}

bool Dialogs::review(QWidget *parent, const Row &report, bool exporting) {
    QDialog d(parent);
    d.setWindowTitle(exporting ? tr("Review export") : tr("Review import"));
    d.resize(800, 520);
    auto layout = new QVBoxLayout(&d);
    layout->addWidget(paragraph(
        str(report, "name") + "  ·  " + str(report, "wm") + "\n" +
        (exporting
             ? tr("Remove private paths, secrets and screenshots before sharing.")
             : tr("Import only saves the profile. Configurations can execute code when loaded. "
                  "Review every file, including those without warnings and any truncated or binary "
                  "content."))));
    if (report["overlay"].toBool())
        layout->addWidget(
            paragraph(tr("Overlay · Keeps your base profile and replaces any previous overlay.")));
    auto requiresList = strings(report["requires"]);
    if (!requiresList.isEmpty())
        layout->addWidget(paragraph(tr("Required programs: %1").arg(requiresList.join(", "))));
    if (report["preview"].toBool() || report["wallpaper"].toBool())
        layout->addWidget(paragraph(tr("Includes image data.")));
    auto split = new QSplitter;
    layout->addWidget(split, 1);
    auto list = new QListWidget;
    split->addWidget(list);
    auto text = new QPlainTextEdit;
    text->setReadOnly(true);
    split->addWidget(text);
    split->setStretchFactor(1, 2);
    int flags = 0;
    for (auto file : report["files"].toArray()) {
        auto entry = file.toObject();
        auto warnings = strings(entry["warnings"]);
        auto item =
            new QListWidgetItem((warnings.isEmpty() ? "" : "⚠  ") + str(entry, "path"), list);
        if (!warnings.isEmpty()) {
            item->setForeground(QColor("#f8c17b"));
            flags++;
        }
        item->setData(Qt::UserRole, entry);
    }
    layout->addWidget(paragraph(tr("%1 files  ·  %2 with warnings").arg(list->count()).arg(flags)));
    QObject::connect(list, &QListWidget::currentRowChanged, &d, [&] {
        if (!list->currentItem())
            return;
        const auto f = list->currentItem()->data(Qt::UserRole).toJsonObject();
        auto info = str(f, "path") + "\n" + strings(f["warnings"]).join(" · ") + "\n\n";
        if (exporting)
            info += str(f, "sha256");
        else if (!f["content"].isString())
            info += tr("Binary file");
        else
            info +=
                str(f, "content") + (f["truncated"].toBool() ? tr("\n… Content truncated") : "");
        text->setPlainText(info);
    });
    list->setCurrentRow(0);
    buttons(d, layout, exporting ? tr("Export") : tr("Import"));
    return d.exec() == QDialog::Accepted;
}

QStringList Dialogs::plan(QWidget *parent, const Row &report, QStringList args) {
    QDialog d(parent);
    d.setWindowTitle(tr("Review changes"));
    d.resize(690, 500);
    auto layout = new QVBoxLayout(&d);
    layout->addWidget(
        paragraph(tr("Only apply profiles you trust. Desktop configurations can run programs.")));
    if (report["overlay"].toBool()) {
        auto base = str(report, "base_profile");
        layout->addWidget(paragraph(base.isEmpty() ? tr("Apply overlay to the current files.")
                                                   : tr("Apply overlay over %1.").arg(base)));
    } else if (args.first() == "clear-overlay") {
        layout->addWidget(paragraph(tr("Remove the overlay and restore the files underneath.")));
    }
    layout->addWidget(
        paragraph(tr("Session: %1 · %2").arg(str(report, "reload"), str(report, "mode"))));
    auto list = new QListWidget;
    layout->addWidget(list, 1);
    int unchanged = 0;
    for (auto v : report["files"].toArray()) {
        auto file = v.toObject();
        if (str(file, "status") == "unchanged" && !file["dirty"].toBool()) {
            unchanged++;
            continue;
        }
        auto prefix = file["dirty"].toBool() ? tr("Local edit · ") : QString();
        auto item =
            new QListWidgetItem(prefix + str(file, "status") + "   " + str(file, "path"), list);
        if (!prefix.isEmpty() || str(file, "status") == "delete")
            item->setForeground(QColor("#ffc48c"));
    }
    layout->addWidget(
        paragraph(tr("%1 changes  ·  %2 unchanged").arg(list->count()).arg(unchanged)));
    auto missing = strings(report["missing"]);
    if (!missing.isEmpty())
        layout->addWidget(paragraph(tr("Missing: %1").arg(missing.join(", "))));
    bool dirty = !report["dirty"].toArray().isEmpty();
    auto force = new QCheckBox(tr("Back up local edits and replace them"));
    if (dirty)
        layout->addWidget(force);
    else
        delete force;
    auto box = buttons(d, layout, tr("Apply changes"));
    auto ok = box->button(QDialogButtonBox::Ok);
    ok->setEnabled(missing.isEmpty() && !dirty);
    if (dirty && missing.isEmpty())
        QObject::connect(force, &QCheckBox::toggled, ok, &QPushButton::setEnabled);
    if (!d.exec())
        return {};
    if (dirty)
        args << "--force";
    return args;
}

QStringList Dialogs::schedule(QWidget *parent, const QJsonArray &rows) {
    QDialog d(parent);
    d.setWindowTitle(tr("Schedule"));
    auto layout = new QVBoxLayout(&d);
    layout->addWidget(paragraph(tr("Switch only between these profiles during an unlocked session. "
                                   "Local edits block automatic changes.")));
    auto day = new QComboBox;
    auto night = new QComboBox;
    for (auto entry : rows) {
        day->addItem(str(entry.toObject(), "name"));
        night->addItem(str(entry.toObject(), "name"));
    }
    night->setCurrentIndex(1);
    auto am = new QTimeEdit(QTime(7, 0));
    auto pm = new QTimeEdit(QTime(20, 0));
    auto form = new QFormLayout;
    layout->addLayout(form);
    form->addRow(tr("Day"), day);
    form->addRow(tr("Start"), am);
    form->addRow(tr("Night"), night);
    form->addRow(tr("Start"), pm);
    buttons(d, layout, tr("Enable timer"));
    if (!d.exec())
        return {};
    return {"schedule",
            "--day",
            day->currentText(),
            "--night",
            night->currentText(),
            "--day-at",
            am->time().toString("HH:mm"),
            "--night-at",
            pm->time().toString("HH:mm")};
}
