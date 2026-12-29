#include <QtWidgets>
using Row=QJsonObject;
static QString backend;
static QString str(Row r,QString k){return r.value(k).toString();}
static QColor color(Row r,int i){
    auto c=QColor(r["palette"].toArray().at(i).toString());
    return c.isValid()?c:QColor("#94929e");
}
static QPixmap picture(QString path,int w){
    if(path.isEmpty())return {};
    QString key=path+QString::number(w)+QString::number(QFileInfo(path).lastModified().toMSecsSinceEpoch());
    QPixmap pm;if(QPixmapCache::find(key,&pm))return pm;
    QImageReader reader(path);reader.setAutoTransform(true);
    QSize s=reader.size();if(s.width()>w)reader.setScaledSize(QSize(w,qMax(1,s.height()*w/s.width())));
    pm=QPixmap::fromImage(reader.read());QPixmapCache::insert(key,pm);return pm;
}
static QPixmap scene(Row row,int w,bool plain=false){
    bool photo=!plain&&!str(row,"photo").isEmpty();
    QPixmap frame(w,w*9/16);frame.fill(color(row,0));
    QPainter p(&frame);p.setRenderHints(QPainter::Antialiasing|QPainter::SmoothPixmapTransform);
    QPixmap pic=picture(str(row,photo?"photo":"wall"),w*2);
    if(!pic.isNull()){
        auto scaled=pic.scaled(frame.size(),Qt::KeepAspectRatioByExpanding,Qt::SmoothTransformation);
        p.drawPixmap((w-scaled.width())/2,(frame.height()-scaled.height())/2,scaled);
    }
    if(plain||photo)return frame;
    p.scale(w/960.,w/960.);
    QColor bg=color(row,0),fg=color(row,1),ac=color(row,2);
    auto box=[&](int x,int y,int a,int b,int r,QColor c){
        p.setPen(Qt::NoPen);p.setBrush(c);p.drawRoundedRect(QRectF(x,y,a,b),r,r);
    };
    auto label=[&](int x,int y,QString t,QColor c,int size=15){
        QFont font("Noto Sans Mono");font.setPixelSize(size);font.setWeight(QFont::Medium);
        p.setFont(font);p.setPen(c);p.drawText(x,y,t);
    };
    QString pos=str(row,"pos");
    if(pos=="links"){
        box(0,0,35,540,0,bg);label(9,24,"◈",ac,18);
        for(int i=1;i<=5;i++)label(12,117+i*32,QString::number(i),i==1?ac:fg);
        label(8,490,"10",fg);label(8,508,"42",fg);
    }else if(pos=="oben"||pos=="unten"){
        int m=row["floating"].toBool()?10:0;
        int y=pos=="oben"?m:506-m;
        box(m,y,960-2*m,34,m+0,bg);
        if(row["waffle"].toBool()){
            for(int i=0;i<6;i++)box(377+i*36,y+7,20,20,4,color(row,i%5+1));
        }else{
            label(15+m,y+23,"◈   1   2   3   4   5",ac);
            label(414,y+22,"Mi   10:42",fg);
        }
        label(793-m,y+22,row["waffle"].toBool()?"Wi-Fi   76%   10:42":"Wi-Fi     76%    EN",fg,13);
    }
    if(row["dock"].toBool()){
        box(352,482,256,47,19,bg);
        for(int j=0;j<6;j++)box(367+j*40,492,26,26,8,color(row,1+j%5));
    }
    int x=(pos=="links"?36:0)+24+row["gap"].toInt(),y=284;
    int r=qBound(0,row["radius"].toInt(),34);
    int line=qBound(0,row["border"].toInt(),5);
    QColor shade(0,0,0,60);box(x+3,y+5,322,151,r,shade);
    box(x,y,322,151,r,ac);bg.setAlpha(247);
    box(x+line,y+line,322-2*line,151-2*line,r,bg);
    label(x+20,y+35,"~  fastfetch",fg,16);
    label(x+20,y+66,"Arch Linux",ac,20);
    label(x+20,y+92,str(row,"detail"),fg,15);
    for(int j=0;j<5;j++)box(x+21+j*37,y+111,35,14,2,color(row,j+1));
    return frame;
}
class Gallery:public QWidget{
    QListWidget *list=new QListWidget;
    QLineEdit *query=new QLineEdit;
    QLabel *art=new QLabel,*title=new QLabel,*detail=new QLabel,*sub=new QLabel,*status=new QLabel,*count=new QLabel,*tones=new QLabel;
    QPushButton *apply=new QPushButton("Übernehmen"),*star=new QPushButton,*filter=new QPushButton("☆"),*undo=new QPushButton("Rückgängig"),*wall=new QPushButton("Simulation"),*tools=new QPushButton("Profil speichern …");
    QJsonArray rows;
    QString active;
    QStringList desktops;
    QString detected;
    bool busy=false;
    Row row(){return list->currentItem()?list->currentItem()->data(Qt::UserRole).toJsonObject():Row{};}
    void error(QString e){QMessageBox::warning(this,"Rice",e.left(900));}
    bool invoke(const QStringList &args,QString &output){
        QProcess proc;
        proc.start(backend,args);
        if(!proc.waitForFinished(-1)||proc.exitStatus()!=QProcess::NormalExit||proc.exitCode()!=0){
            error(QString::fromUtf8(proc.readAllStandardError()));return false;
        }
        output=QString::fromUtf8(proc.readAllStandardOutput()).trimmed();
        return true;
    }
    void importBundle(){
        auto folder=QFileDialog::getExistingDirectory(this,"Ordner mit rice.toml wählen");
        if(folder.isEmpty())return;
        QString report;
        if(!invoke({"inspect",folder},report))return;
        QMessageBox review(QMessageBox::Question,"Profil importieren",
            "Profil nur speichern? Prüfe fremde Konfigurationen vor dem Aktivieren.",
            QMessageBox::Yes|QMessageBox::Cancel,this);
        review.setDefaultButton(QMessageBox::Cancel);
        review.setTextFormat(Qt::PlainText);
        review.setInformativeText(report.left(600));
        review.setDetailedText(report);
        if(review.exec()!=QMessageBox::Yes)return;
        auto name=QInputDialog::getText(this,"Import","Profilname",QLineEdit::Normal,
            report.section(" · ",0,0)).trimmed();
        if(name.isEmpty()||!invoke({"import",folder,"--name",name},report))return;
        filter->setChecked(false);query->clear();load(name);
    }
    void exportBundle(){
        if(row().isEmpty())return;
        const auto name=str(row(),"name");
        QStringList selected;
        if(row()["imported"].toBool()){
            QString root=str(row(),"config_dir");
            if(root.isEmpty())return;
            auto files=QFileDialog::getOpenFileNames(this,"Dateien aus dem Profil auswählen",root);
            if(files.isEmpty())return;
            for(const auto &file:files)selected<<"--file"<<QDir(root).relativeFilePath(file);
        }
        auto dir=QFileDialog::getExistingDirectory(this,"Zielordner für neuen Profilordner auswählen");
        if(dir.isEmpty())return;
        auto folder=QDir(dir).filePath(name);
        QStringList args{"export",name,folder};
        QString report;
        if(!invoke(args+selected,report))return;
        QMessageBox::information(this,"Export","Gespeichert in "+folder+
            "\nPrüfe vor der Weitergabe persönliche Daten, Pfade und Nutzungsrechte.");
    }
    void load(QString target){
        QProcess pr;pr.start(backend,{"catalog"});
        if(!pr.waitForFinished(15000)||pr.exitCode()!=0){error(QString::fromUtf8(pr.readAllStandardError()));return;}
        Row data=QJsonDocument::fromJson(pr.readAllStandardOutput()).object();
        active=str(data,"current");rows=data["items"].toArray();
        desktops.clear();for(auto wm:data["desktops"].toArray())desktops<<wm.toString();
        detected=str(data,"detected");
        undo->setEnabled(data["undo"].toBool());undo->setToolTip("Letzten Profilwechsel zurücknehmen");
        status->setText("●  Aktiv    "+active);
        rebuild(target.isEmpty()?active:target);
    }
    void rebuild(QString target){
        QSignalBlocker block(list);list->clear();int select=0;
        for(auto item:rows){
            Row r=item.toObject();QString n=str(r,"name");
            if(filter->isChecked()&&!r["fav"].toBool())continue;
            if(!(n+" "+str(r,"detail")).contains(query->text().trimmed(),Qt::CaseInsensitive))continue;
            if(n==target)select=list->count();
            QPixmap thumb=scene(r,144);QIcon icon(thumb);icon.addPixmap(thumb,QIcon::Selected);
            auto it=new QListWidgetItem(icon,n+(r["fav"].toBool()?"  ★":""),list);
            it->setSizeHint({238,55});it->setData(Qt::UserRole,r);
            it->setToolTip(n+"  ·  "+str(r,"detail"));
            if(n==active)it->setForeground(QColor("#a3e6c6"));
        }
        if(list->count())list->setCurrentRow(select);
        count->setText(QString::number(list->count())+" Profile");updateView();
    }
    void updateView(){
        Row r=row();bool valid=!r.isEmpty();
        star->setEnabled(valid);wall->setVisible(valid&&(!str(r,"photo").isEmpty()||!str(r,"wall").isEmpty()));
        wall->setText(str(r,"photo").isEmpty()?"Nur Bild":"Simulation");
        star->setText(r["fav"].toBool()?"★":"☆");
        auto name=str(r,"name");
        title->setText(valid?name:"Keine Treffer");
        auto absent=r["missing"].toArray().toVariantList();
        QStringList missing;for(auto x:absent)missing<<x.toString();
        apply->setEnabled(valid&&missing.isEmpty()&&!busy);
        apply->setText(name==active?"Neu anwenden":"Übernehmen");
        art->clear();tones->clear();
        if(!valid){detail->setText("Profil speichern oder Filter ändern");sub->clear();return;}
        bool simple=wall->isChecked()&&!wall->isHidden();
        bool imageOnly=simple&&str(r,"photo").isEmpty();
        if(simple)r["photo"]="";
        art->setPixmap(scene(r,1120,imageOnly).scaled(560,315,Qt::KeepAspectRatio,Qt::SmoothTransformation));
        bool simulated=wall->isChecked()||str(r,"photo").isEmpty();
        detail->setText(str(r,"detail")+(r["imported"].toBool()?"  ·  Hyprland-Profil":""));
        QString label=r["imported"].toBool()?"Simulation mit Profilfarben":"Beispielansicht · Farben und Layout sind Platzhalter";
        if(imageOnly)label="Hintergrundbild";
        sub->setText(missing.isEmpty()?(simulated?label:"Gespeichertes Bildschirmfoto"):"Fehlt: "+missing.join(", "));
        tones->setVisible(simulated);
        QPixmap pal(186,24);pal.fill(Qt::transparent);QPainter p(&pal);
        p.setRenderHint(QPainter::Antialiasing);QStringList colors;
        for(int i=0;i<6;i++){QColor c=color(r,i);colors<<c.name();p.setBrush(c);p.setPen(QColor("#6b7182"));p.drawRoundedRect(1+31*i,1,25,21,6,6);}
        p.end();tones->setPixmap(pal);tones->setToolTip(colors.join("  "));
    }
    void action(QString op){
        if(busy)return;
        QString name=str(row(),"name");
        if(op=="use"||op=="undo"){
            QMessageBox prompt(QMessageBox::Question,"Rice Manager",
                "Konfigurationsdateien ersetzen und die Sitzung neu laden?",
                QMessageBox::Yes|QMessageBox::No,this);
            prompt.setDefaultButton(QMessageBox::No);
            prompt.setTextFormat(Qt::PlainText);
            if(op=="use"){
                QProcess plan;
                plan.start(backend,{"plan",name});
                if(!plan.waitForFinished(15000)||plan.exitCode()!=0){
                    error(QString::fromUtf8(plan.readAllStandardError()));
                    return;
                }
                prompt.setInformativeText("Nur vertrauenswürdige Profile anwenden.\n"+
                    QString::fromUtf8(plan.readAllStandardOutput()).left(800));
            }
            if(prompt.exec()!=QMessageBox::Yes)return;
        }
        QStringList args{op};if(op=="favorite"||op=="use")args<<name;
        busy=true;setEnabled(false);status->setText("Bitte warten …");

        auto pr=new QProcess(this);
        connect(pr,&QProcess::finished,this,[=,this](int code,QProcess::ExitStatus){
            busy=false;setEnabled(true);
            if(code)error(QString::fromUtf8(pr->readAllStandardError()).trimmed());
            if(!code&&(op=="use"||op=="undo")){query->clear();filter->setChecked(false);}
            load(op=="favorite"||code?name:QString());pr->deleteLater();
            if(!code&&(op=="use"||op=="undo"))close();
        });
        pr->start(backend,args);
    }
    void moveBy(int i){if(list->count())list->setCurrentRow((list->currentRow()+list->count()+i)%list->count());}
    void closeEvent(QCloseEvent*e)override{if(busy)e->ignore();else e->accept();}
public:
    Gallery(QString target){
        setWindowTitle("Rice Manager");setObjectName("root");setFixedSize(904,602);
        setStyleSheet(R"(
        QWidget {color:#edeff5; font:14px "Noto Sans";}
        #root {background:#15171e;}
        #brand {font: bold 24px "Noto Sans"; color:#a3e6c6;}
        #title {font:bold 23px "Noto Sans";}
        #quiet {color:#a6acbc;font-size:13px;}
        #status {color:#a3e6c6;}
        QLineEdit,QPushButton {background:#252933;border:1px solid #373c49;border-radius:9px;padding:8px 12px;}
        QLineEdit:focus,QPushButton:focus {border:1px solid #8bc7ad;}
        QPushButton:hover {background:#343946;}
        QPushButton:checked {color:#ffdc91;background:#433c32;}
        QPushButton:disabled {color:#7d8290;}
        QPushButton#go {background:#a3e6c6;border:none;color:#14251e;font-weight:bold;padding:11px 22px;}
        QPushButton#go:hover {background:#c2f5de;}
        QPushButton#go:disabled {background:#44504f;color:#c0c5c6;}
        QListWidget {background:transparent;outline:0;border:none;}
        QListWidget::item {border-radius:8px;padding:0 6px;}
        QListWidget::item:hover {background:#222630;}
        QListWidget::item:selected {background:#323847;color:#fff;}
        QToolTip {color:white;background:#242833;border:1px solid #494d5c;}
        )");
        auto main=new QVBoxLayout(this);main->setContentsMargins(25,18,25,20);main->setSpacing(13);
        auto top=new QHBoxLayout;main->addLayout(top);
        auto brand=new QLabel("Rice");brand->setObjectName("brand");top->addWidget(brand);top->addSpacing(10);
        count->setObjectName("quiet");top->addWidget(count);top->addStretch();
        status->setObjectName("status");top->addWidget(status);top->addSpacing(15);
        top->addWidget(undo);top->addWidget(tools);
        auto body=new QHBoxLayout;body->setSpacing(22);main->addLayout(body,1);
        auto left=new QVBoxLayout;left->setSpacing(9);body->addLayout(left,1);
        auto find=new QHBoxLayout;left->addLayout(find);
        query->setPlaceholderText("Profile suchen …");query->setClearButtonEnabled(true);find->addWidget(query);
        filter->setCheckable(true);filter->setToolTip("Nur Favoriten");filter->setFixedWidth(43);find->addWidget(filter);
        list->setIconSize({66,38});list->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);list->setSpacing(2);
        left->addWidget(list,1);
        auto hints=new QLabel("↑ ↓  Blättern      Strg + F  Suche");hints->setObjectName("quiet");left->addWidget(hints);
        auto right=new QVBoxLayout;body->addLayout(right);right->setSpacing(10);
        auto head=new QHBoxLayout;right->addLayout(head);
        title->setObjectName("title");head->addWidget(title,1);
        star->setToolTip("Favorit umschalten");star->setFixedWidth(43);head->addWidget(star);
        wall->setCheckable(true);head->addWidget(wall);
        for(auto l:{title,status,sub,detail})l->setTextFormat(Qt::PlainText);
        detail->setObjectName("quiet");right->addWidget(detail);
        art->setFixedSize(560,315);art->setStyleSheet("background:#222630");right->addWidget(art);
        sub->setFixedWidth(560);sub->setWordWrap(true);sub->setObjectName("quiet");right->addWidget(sub);right->addStretch();
        auto foot=new QHBoxLayout;right->addLayout(foot);foot->addWidget(tones);foot->addStretch();
        for(int i:{-1,1}){
            auto b=new QPushButton(i==-1?"←":"→");b->setFixedWidth(43);
            connect(b,&QPushButton::clicked,this,[=,this]{moveBy(i);});foot->addWidget(b);
        }
        apply->setObjectName("go");foot->addWidget(apply);
        connect(list,&QListWidget::currentRowChanged,this,[this]{updateView();});
        connect(filter,&QPushButton::toggled,this,[this]{rebuild(str(row(),"name"));});
        connect(query,&QLineEdit::textChanged,this,[this]{rebuild(str(row(),"name"));});
        connect(wall,&QPushButton::toggled,this,[this]{updateView();});
        connect(apply,&QPushButton::clicked,this,[this]{action("use");});
        tools->setText("Profile");
        auto menu=new QMenu(tools);tools->setMenu(menu);
        menu->addAction("Importieren …",this,[this]{importBundle();});
        menu->addAction("Exportieren …",this,[this]{exportBundle();});
        menu->addSeparator();
        menu->addAction("Profil speichern …",this,[this]{
            QString name=QInputDialog::getText(this,"Profil speichern","Name des neuen Profils").trimmed();
            if(name.isEmpty())return;
            bool full=false;
            for(const auto &item:rows){
                auto entry=item.toObject();
                if(str(entry,"name")==name){error("Name bereits vergeben");return;}
                if(str(entry,"name")==active)full=entry["imported"].toBool();
            }
            if(full){
                auto choice=QMessageBox::question(this,"Hyprland-Profil",
                    "Aktuellen Rice vollständig speichern? Mit Nein wählst du einzelne Dateien aus.",
                    QMessageBox::Yes|QMessageBox::No|QMessageBox::Cancel,QMessageBox::Cancel);
                if(choice==QMessageBox::Cancel)return;
                if(choice==QMessageBox::Yes){
                    QProcess save;save.start(backend,{"full","save",name});
                    if(!save.waitForFinished(-1)||save.exitCode()!=0)error(QString::fromUtf8(save.readAllStandardError()));
                    else load(name);
                    return;
                }
            }
            QString wm=QInputDialog::getItem(this,"Window Manager","Sitzung",desktops,qMax(0,int(desktops.indexOf(detected))),false);
            if(wm.isEmpty())return;
            QString root=qEnvironmentVariable("XDG_CONFIG_HOME",QDir::homePath()+"/.config");
            QStringList files=QFileDialog::getOpenFileNames(this,"Konfigurationsdateien auswählen",root);
            if(files.isEmpty())return;
            QStringList args{"save",name,"--wm",wm,"--"};
            for(const auto &file:files)args<<QDir(root).relativeFilePath(file);
            QProcess proc;proc.start(backend,args);
            if(!proc.waitForFinished(-1)||proc.exitCode()!=0)error(QString::fromUtf8(proc.readAllStandardError()));
            else load(name);
        });
        connect(star,&QPushButton::clicked,this,[this]{action("favorite");});
        connect(undo,&QPushButton::clicked,this,[this]{action("undo");});
        new QShortcut(QKeySequence::Find,this,[this]{query->setFocus();query->selectAll();});
        new QShortcut(QKeySequence(Qt::Key_Escape),this,[this]{close();});
        for(int i:{-1,1})new QShortcut(QKeySequence(i==-1?Qt::Key_Left:Qt::Key_Right),list,[this,i]{moveBy(i);},Qt::WidgetShortcut);
        connect(query,&QLineEdit::returnPressed,this,[this]{list->setFocus();});
        new QShortcut(QKeySequence(Qt::Key_Return),list,[this]{if(apply->isEnabled())action("use");},Qt::WidgetShortcut);
        load(target);list->setFocus();
    }
};
int main(int argc,char**argv){
    QApplication app(argc,argv);
    backend=QCoreApplication::applicationDirPath()+"/rice-manager";
    if(!QFileInfo(backend).isExecutable()){
        qCritical()<<"Install rice-manager next to rice-gallery";
        return 1;
    }
    app.setStyle("Fusion");QPixmapCache::setCacheLimit(90000);
    auto args=app.arguments();
    Gallery w(args.value(1));w.show();
    if(qEnvironmentVariableIsSet("RICE_RENDER")){
        app.processEvents();return w.grab().save(qEnvironmentVariable("RICE_RENDER"))?0:1;
    }
    return app.exec();
}
