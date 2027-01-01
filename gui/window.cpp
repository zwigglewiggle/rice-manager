#include "dialogs.hpp"
#include "gallery.hpp"

void Gallery::showMenu() {
    auto name = str(row(), "name");
    QMenu menu(this);
    menu.addAction(tr("Compare with live files…"), this, [this, name] {
        invoke(
            {"diff", name, "--text"},
            [this, name](const QByteArray &text) {
                Dialogs::report(this, name, QString::fromUtf8(text));
            },
            true);
    });
    auto updateFiles = menu.addAction(tr("Update from live files…"), this, [this, name] {
        if (Dialogs::confirm(
                this, tr("Update profile"),
                tr("Replace the saved files in %1 with the current configuration?").arg(name)))
            mutate({"update", name}, name);
    });
    updateFiles->setEnabled(name != str(catalog, "base_profile"));
    if (name == active && catalog["overlay"].toBool())
        menu.addAction(clearOverlay);
    menu.addAction(tr("Rename…"), this, [this, name] {
        auto value = QInputDialog::getText(this, tr("Rename profile"), tr("New name"),
                                           QLineEdit::Normal, name)
                         .trimmed();
        if (!value.isEmpty() && value != name)
            mutate({"rename", name, value}, value);
    });
    menu.addSeparator();
    if (name == active)
        menu.addAction(tr("Capture screenshot…"), this, [this, name] {
            if (!Dialogs::confirm(this, tr("Capture screenshot"),
                                  tr("Save a screenshot of the current desktop? Visible windows "
                                     "will be included.")))
                return;
            hide();
            QTimer::singleShot(450, this, [this, name] { mutate({"capture", name}, name); });
        });
    menu.addAction(tr("Choose screenshot…"), this, [this, name] {
        auto file = QFileDialog::getOpenFileName(this, tr("Screenshot"));
        if (!file.isEmpty())
            mutate({"set-preview", name, file}, name);
    });
    if (!str(row(), "photo").isEmpty())
        menu.addAction(tr("Clear screenshot"), this,
                       [this, name] { mutate({"clear-preview", name}, name); });
    menu.addAction(tr("Export…"), this, &Gallery::exportBundle);
    menu.addSeparator();
    auto remove = menu.addAction(tr("Delete…"), this, [this, name] {
        if (Dialogs::confirm(this, tr("Delete profile"),
                             tr("Remove %1 from your profiles?").arg(name)))
            mutate({"delete", name});
    });
    remove->setEnabled(name != active && name != str(catalog, "base_profile"));
    menu.exec(more->mapToGlobal(more->rect().bottomLeft()));
}

void Gallery::setup() {
    setObjectName("root");
    setWindowTitle("Rice Manager");
    list->setObjectName("profiles");
    query->setObjectName("search");
    apply->setAccessibleName(tr("Apply profile"));
    star->setObjectName("favorite");
    filter->setObjectName("favoritesOnly");
    undo->setObjectName("undo");
    discover->setAccessibleName(tr("Community"));
    local->setAccessibleName(tr("My profiles"));
    setWindowIcon(QIcon(brandIcon(64)));
    resize(1060, 690);
    setMinimumSize(720, 470);
    setAcceptDrops(true);
    setStyleSheet(R"(
        QWidget { color:#e7edf5; font:14px "Noto Sans"; }
        QWidget#root, QDialog, QMessageBox {background:#12161e;}
        QWidget#sidebar {background:#191f29;border-radius:16px;}
        QLabel#brand { font:bold 21px "Noto Sans";letter-spacing:-.7px; }
        QLabel#title { font:bold 26px "Noto Sans";letter-spacing:-.7px; }
        QLabel#quiet {color:#a2afbf;font-size:13px;}
        QLabel#status {color:#97dec9;font-size:13px;}
        QLabel#count {color:#96a4b9;font-size:12px;font-weight:600;}
        QLineEdit,QPushButton,QComboBox,QTimeEdit {background:#242d3b;border:1px solid #323e4f;border-radius:9px;padding:8px 12px;}
        QLineEdit {selection-background-color:#376163;}
        QLineEdit:focus,QPushButton:focus {border:1px solid #8bc7ad;}
        QPushButton:hover {background:#303e50;}
        QPushButton#scheduleNotice {background:#332f29;color:#ffdc91;border:1px solid #62533d;padding:6px 12px;}
        QPushButton#scheduleNotice:hover {background:#433c32;}
        QPushButton:checked {color:#ffdc91;background:#433c32;}
        QPushButton:disabled {color:#778495;}
        QPushButton#go {background:#a3e6cf;border:none;color:#102d26;font-weight:600;padding:11px 22px;}
        QPushButton#go:hover {background:#bff4e3;}
        QPushButton#go:disabled {background:#354a4d;color:#b1bfcb;}
        QPushButton#tab {background:transparent;color:#9daac0;border:1px solid transparent;padding:8px 4px;}
        QPushButton#tab:checked {background:#253a40;color:#aff2dc;border:1px solid #38585b;}
        QPushButton#tab:hover {background:#26333e;}
        QListWidget,QPlainTextEdit,QComboBox QAbstractItemView {background:#191f29;outline:0;border:none;selection-background-color:#314a53;}
        QScrollBar:vertical {width:6px;background:#1a222e;margin:0;}
        QScrollBar::handle:vertical {background:#445365;border-radius:3px;min-height:25px;}
        QScrollBar::add-line:vertical,QScrollBar::sub-line:vertical {height:0;}
        QScrollBar::add-page:vertical,QScrollBar::sub-page:vertical {background:transparent;}
        QListWidget::item {border-radius:9px;padding:0 6px;}
        QListWidget::item:hover {background:#232d3b;}
        QListWidget::item:selected {background:#303e4d;color:#f4f8ff;}
        QMenu {background:#202735;border:1px solid #364253;padding:6px;}
        QMenu::item {padding:7px 17px;border-radius:5px;}
        QMenu::item:disabled{color:#7d8799;}
        QMenu::item:selected {background:#354458;}
        QMenu::separator {height:1px;background:#3c4452;margin:5px;}
        QToolTip {color:white;background:#242833;border:1px solid #494d5c;}
        QTabWidget::pane {border:1px solid #364253;}
        QTabBar::tab {background:#202735;padding:9px;}
        QTabBar::tab:selected {background:#31434d;}
        QCheckBox::indicator {width:17px;height:17px;border:1px solid #698193;border-radius:5px;}
        QCheckBox::indicator:checked {background:#93decb;}
    )");

    auto main = new QVBoxLayout(this);
    main->setContentsMargins(23, 18, 23, 20);
    main->setSpacing(18);
    auto top = new QHBoxLayout;
    main->addLayout(top);
    auto icon = new QLabel;
    icon->setPixmap(brandIcon(35));
    top->addWidget(icon);
    auto brand = new QLabel("Rice Manager");
    brand->setObjectName("brand");
    top->addWidget(brand);
    top->addStretch();
    status->setObjectName("status");
    status->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    status->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
    top->addWidget(status, 2);
    top->addSpacing(12);
    undo->setText(tr("Undo"));
    undo->setToolTip(tr("Undo the last switch"));
    top->addWidget(undo);
    create->setText(tr("+  New profile"));
    create->setObjectName("go");
    top->addWidget(create);
    tools->setText("☰");
    tools->setToolTip(tr("Profile tools"));
    top->addWidget(tools);
    auto toolsMenu = new QMenu(tools);
    tools->setMenu(toolsMenu);
    toolsMenu->addAction(tr("Import folder…"), this, [this] { importBundle(); });
    saveFull = toolsMenu->addAction(tr("Save full Hyprland session…"), this, [this] {
        auto name = QInputDialog::getText(this, tr("Full session"), tr("Profile name")).trimmed();
        if (!name.isEmpty())
            mutate({"full", "save", name}, name);
    });
    toolsMenu->addSeparator();
    toolsMenu->addAction(tr("Create backup…"), this, [this] {
        auto name = QInputDialog::getText(this, tr("Backup"), tr("Backup name")).trimmed();
        if (!name.isEmpty())
            mutate({"backup", name}, active);
    });
    toolsMenu->addAction(tr("Restore backup…"), this, [this] {
        const auto entries = strings(catalog["backups"]);
        if (entries.isEmpty()) {
            QMessageBox::information(this, "Rice", tr("No backups yet."));
            return;
        }
        auto name = QInputDialog::getItem(this, tr("Restore backup"), tr("Backup"), entries,
                                          entries.size() - 1, false);
        if (!name.isEmpty())
            action({"restore", name});
    });
    clearOverlay =
        toolsMenu->addAction(tr("Remove overlay…"), this, [this] { action({"clear-overlay"}); });
    clearOverlay->setObjectName("clearOverlay");
    toolsMenu->addAction(tr("Reset session…"), this, [this] { action({"reset"}); });
    toolsMenu->addSeparator();
    auto schedule = toolsMenu->addAction(tr("Day and night…"), this, [this] {
        auto args = Dialogs::schedule(this, catalog);
        if (!args.isEmpty())
            mutate(args, active);
    });
    schedule->setObjectName("schedule");
    scheduleNotice->setObjectName("scheduleNotice");
    scheduleNotice->setToolTip(tr("Review the day and night schedule"));
    scheduleNotice->hide();
    main->addWidget(scheduleNotice);
    connect(scheduleNotice, &QPushButton::clicked, schedule, &QAction::trigger);
    toolsMenu->addAction(tr("Disable timer"), this, [this] { mutate({"schedule-off"}, active); });
    auto integrity = toolsMenu->addAction(tr("Check integrity"), this, [this] {
        invoke(
            {"check", "--json"},
            [this](const QByteArray &data) {
                const auto info = QJsonDocument::fromJson(data).object();
                if (!info["profiles"].isArray() || !info["backups"].isArray() ||
                    !info["objects"].isDouble()) {
                    handleError(tr("Invalid integrity report"));
                    return;
                }
                Dialogs::report(
                    this, tr("Integrity check"),
                    tr("Verification complete.\n\nProfiles · %1\nBackups · %2\nStored objects · %3")
                        .arg(info["profiles"].toArray().size())
                        .arg(info["backups"].toArray().size())
                        .arg(info["objects"].toInteger()));
            },
            true);
    });
    integrity->setObjectName("checkIntegrity");
    toolsMenu->addAction(tr("Diagnostics"), this, [this] {
        invoke(
            {"doctor"},
            [this](const QByteArray &data) {
                Dialogs::report(this, tr("Diagnostics"), QString::fromUtf8(data));
            },
            true);
    });
    toolsMenu->addAction(tr("Refresh"), this, [this] { load(str(row(), "name")); });
    migrate->setText(tr("Migrate existing Hyprland profiles…"));
    migrate->hide();
    main->addWidget(migrate);
    connect(migrate, &QPushButton::clicked, this, [this] {
        invoke(
            {"migrate", "--dry-run", "--json"},
            [this](const QByteArray &output) {
                const auto review = QJsonDocument::fromJson(output).object();
                const auto id = str(review, "id");
                if (id.isEmpty() || !review["dry_run"].toBool() || !review["profiles"].isArray()) {
                    handleError(tr("Invalid migration preview"));
                    return;
                }
                if (Dialogs::migration(this, review))
                    mutate({"migrate", "--reviewed", id});
            },
            true);
    });
    recover->setText(tr("Interrupted switch · Recover session…"));
    recover->hide();
    main->addWidget(recover);
    connect(recover, &QPushButton::clicked, this, [this] {
        if (Dialogs::confirm(
                this, tr("Recovery"),
                tr("Restore the files from before the interrupted switch and reload the desktop?")))
            mutate({"recover"});
    });
    auto body = new QHBoxLayout;
    body->setSpacing(22);
    main->addLayout(body, 1);
    auto sidebar = new QWidget;
    sidebar->setObjectName("sidebar");
    sidebar->setMinimumWidth(225);
    sidebar->setMaximumWidth(375);
    auto left = new QVBoxLayout(sidebar);
    left->setContentsMargins(13, 14, 13, 13);
    left->setSpacing(12);
    body->addWidget(sidebar, 3);
    auto tabs = new QHBoxLayout;
    left->addLayout(tabs);
    tabs->setSpacing(3);
    local->setText(tr("My profiles"));
    discover->setText(tr("Community"));
    for (auto button : {local, discover}) {
        button->setObjectName("tab");
        button->setCheckable(true);
        tabs->addWidget(button, 1);
        connect(button, &QPushButton::clicked, this, [this, button] {
            switchTab(button == discover);
            load();
        });
    }
    auto find = new QHBoxLayout;
    left->addLayout(find);
    query->setPlaceholderText(tr("Find a profile…"));
    query->setClearButtonEnabled(true);
    find->addWidget(query);
    filter->setText("☆");
    filter->setCheckable(true);
    filter->setToolTip(tr("Favorites only"));
    filter->setFixedWidth(43);
    find->addWidget(filter);
    count->setObjectName("count");
    left->addWidget(count);
    list->setIconSize({72, 41});
    list->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    list->setSpacing(2);
    left->addWidget(list, 1);
    auto hints = new QLabel(tr("↑ ↓  Browse      Ctrl+F  Search"));
    hints->setObjectName("quiet");
    left->addWidget(hints);
    body->addWidget(panel, 7);
    auto right = new QVBoxLayout(panel);
    right->setContentsMargins(0, 7, 0, 5);
    right->setSpacing(8);
    auto head = new QHBoxLayout;
    right->addLayout(head);
    title->setObjectName("title");
    title->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    head->addWidget(title, 1);
    star->setToolTip(tr("Toggle favorite"));
    star->setFixedWidth(42);
    head->addWidget(star);
    wall->setCheckable(true);
    head->addWidget(wall);
    more->setText("•••");
    more->setToolTip(tr("Manage profile"));
    head->addWidget(more);
    for (auto l : {title, status, sub, detail, hint})
        l->setTextFormat(Qt::PlainText);
    detail->setObjectName("quiet");
    detail->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    right->addWidget(detail);
    right->addWidget(art, 1);
    sub->setWordWrap(true);
    sub->setObjectName("quiet");
    sub->setMaximumHeight(54);
    right->addWidget(sub);
    right->addSpacing(7);
    auto foot = new QHBoxLayout;
    right->addLayout(foot);
    foot->addWidget(tones);
    foot->addStretch();
    tones->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    tones->setMinimumWidth(80);
    tones->setMaximumWidth(168);
    foot->setStretch(0, 2);
    for (int i : {-1, 1}) {
        auto b = new QPushButton(i == -1 ? "←" : "→");
        b->setFixedWidth(43);
        connect(b, &QPushButton::clicked, this, [this, i] { moveBy(i); });
        foot->addWidget(b);
    }
    apply->setObjectName("go");
    foot->addWidget(apply);
    auto intro = new QVBoxLayout(welcome);
    body->addWidget(welcome, 7);
    intro->addStretch();
    auto mark = new QLabel;
    mark->setPixmap(brandIcon(72));
    intro->addWidget(mark, 0, Qt::AlignLeft);
    auto begin = new QLabel(tr("Your desktop, saved."));
    begin->setObjectName("title");
    intro->addWidget(begin);
    hint->setWordWrap(true);
    hint->setObjectName("quiet");
    hint->setMaximumWidth(420);
    intro->addWidget(hint);
    intro->addSpacing(12);
    auto saveFirst = new QPushButton(tr("Save current setup…"));
    saveFirst->setObjectName("go");
    intro->addWidget(saveFirst, 0, Qt::AlignLeft);
    auto browse = new QPushButton(tr("Browse community profiles"));
    intro->addWidget(browse, 0, Qt::AlignLeft);
    intro->addStretch();
    welcome->hide();
    connect(saveFirst, &QPushButton::clicked, this, &Gallery::save);
    connect(browse, &QPushButton::clicked, discover, &QPushButton::click);
    connect(list, &QListWidget::currentRowChanged, this, &Gallery::updateView);
    connect(filter, &QPushButton::toggled, this, [this] { rebuild(str(row(), "name")); });
    connect(query, &QLineEdit::textChanged, this, [this] { rebuild(str(row(), "name")); });
    connect(wall, &QPushButton::toggled, this, &Gallery::updateView);
    connect(create, &QPushButton::clicked, this, &Gallery::save);
    connect(more, &QPushButton::clicked, this, &Gallery::showMenu);
    connect(apply, &QPushButton::clicked, this, [this] {
        if (discover->isChecked())
            importBundle(str(row(), "folder"));
        else
            action({"use", str(row(), "name")});
    });
    connect(star, &QPushButton::clicked, this, [this] {
        auto name = str(row(), "name");
        mutate({"favorite", name}, name);
    });
    connect(undo, &QPushButton::clicked, this, [this] { action({"undo"}); });
    new QShortcut(QKeySequence::Find, this, [this] {
        query->setFocus();
        query->selectAll();
    });
    new QShortcut(QKeySequence(Qt::Key_Escape), this, [this] { close(); });
    for (int i : {-1, 1})
        new QShortcut(
            QKeySequence(i == -1 ? Qt::Key_Left : Qt::Key_Right), list, [this, i] { moveBy(i); },
            Qt::WidgetShortcut);
    connect(query, &QLineEdit::returnPressed, this, [this] { list->setFocus(); });
    new QShortcut(
        QKeySequence(Qt::Key_Return), list,
        [this] {
            if (apply->isEnabled())
                apply->click();
        },
        Qt::WidgetShortcut);
}
void Gallery::dragEnterEvent(QDragEnterEvent *e) {
    const auto urls = e->mimeData()->urls();
    if (!busy && urls.size() == 1 && urls[0].isLocalFile() &&
        QFileInfo(urls[0].toLocalFile() + "/rice.toml").isFile())
        e->acceptProposedAction();
}
void Gallery::dropEvent(QDropEvent *e) {
    if (busy)
        return;
    const auto urls = e->mimeData()->urls();
    if (urls.size() != 1 || !urls[0].isLocalFile())
        return;
    e->acceptProposedAction();
    importBundle(urls[0].toLocalFile());
}
