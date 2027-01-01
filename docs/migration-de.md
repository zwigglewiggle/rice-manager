# Von der alten Hyprland-Sammlung zur Beta

Für Nutzer mit einer bestehenden Sammlung in `~/.local/share/rice` oder
einem früheren Import in `~/.local/share/rice-manager`. Wer mit einem
neuen Desktop beginnt, kann direkt ein [Dateiprofil anlegen](../README.md#first-use).
Alle Schritte laufen unter deinem Benutzerkonto. Der Probelauf und die
eigentliche Übernahme sind getrennt. Für den Wechsel ist kein Neustart nötig.

## 1. Vor dem Installieren prüfen

Öffne im Projektverzeichnis eine Bash. Prüfe, welche Programme dein Terminal
und deine Tastenkürzel bisher starten. Schließe die alte Galerie. Löse eine
eventuell noch offene Wiederherstellung mit der bisherigen Version auf.

```bash
type -a rice rice-manager rice-gallery
rice-manager --version
(
  set -euo pipefail
  cargo build --release --locked
  beta="$PWD/target/release/rice-manager"
  "$beta" --version
  "$beta" migrate --dry-run
)
```

Der Probelauf prüft die gespeicherten Prüfsummen, die aktuelle Konfiguration
und vorhandene Sicherungen. Er arbeitet mit temporären Kopien und führt
keine Profilprogramme aus. Plane etwas freien Speicher im temporären Verzeichnis
ein. Bei Fehlern zuerst die Ursache klären. Ändere keine Prüfsummen von Hand.

**Achte besonders auf lokale Änderungen.** Steht etwa `fish/config.fish`
in der Liste, bleibt die aktuelle Datei bei der Migration erhalten. Ein
Wechsel, der sie überschreiben würde, bleibt gesperrt, bis du die Änderung
geprüft hast. Monitor-, Arbeitsflächen- und Idle-Dateien bleiben lokal.

## 2. Einen unabhängigen Rückweg anlegen

Schließe Browser und andere Programme, die laufend in `~/.config` schreiben.
Sonst bricht die Sicherung ab, weil sich Dateien beim Lesen ändern.
Beende laufende automatische Profilwechsel und pausiere die Synchronisation
deiner Konfiguration. Prüfe alte Zeitpläne mit
`systemctl --user list-timers`. Lege die Sicherung auf einem ausreichend
großen, privaten Datenträger ab. Diese Befehle verwenden das Home-Verzeichnis
und die üblichen XDG-Pfade. Bei abweichenden XDG-Verzeichnissen nimm die
tatsächlich verwendeten Verzeichnisse in die Sicherung auf.

```bash
backup=$(
  set -euo pipefail
  umask 077
  trap 'printf "Sicherung fehlgeschlagen. Hier abbrechen.\n" >&2' ERR
  dir=$(mktemp -d "$HOME/rice-backup-XXXXXXXX")
  cd "$HOME"
  files=()
  for path in .config .local/share/rice .local/share/rice-manager \
              .local/share/konsole .local/share/color-schemes \
              .local/state/quickshell/user/generated .local/share/ii57 \
              .local/bin/rice .local/bin/rice-manager .local/bin/rice-gallery \
              .vim/plugin/rice.vim .vimrc; do
    if [[ -e "$path" || -L "$path" ]]; then files+=("$path"); fi
  done
  tar --acls --xattrs -cpf "$dir/vorher.tar" -- "${files[@]}"
  cd "$dir"
  sha256sum vorher.tar > SHA256SUMS
  sha256sum -c SHA256SUMS >&2
  tar -tf vorher.tar > inhalt.txt
  printf '%s\n' "$dir"
)
[[ -n "$backup" ]] && printf 'Sicherung unter %s\n' "$backup"
```

Gehe nur weiter, wenn die Prüfsumme stimmt und „Sicherung unter“ mit einem
Verzeichnis erscheint. Notiere den vollständigen Pfad. Die Variable `backup`
gilt nur in dieser Bash. Prüfe in `inhalt.txt`, ob die
bisherigen Programme, Konfigurationen und beide Speicher enthalten sind.
Symlinks werden als Links gesichert. Sichere deren Ziele und externe
Hintergrundbilder bei Bedarf separat. Das Archiv kann private Daten enthalten.

## 3. Bewusst installieren und übernehmen

Wenn du die Beta einsetzen möchtest, wähle **eine** Installationsart. Für
eine vorhandene Installation unter `~/.local/bin` ist die lokale Variante
am einfachsten. Für eine Paketinstallation folge der
[Arch-Anleitung](../README.md#install-on-arch-linux). Beachte die Reihenfolge
im `PATH` und absolute Pfade in bestehenden Tastenkürzeln.

```bash
(
  set -euo pipefail
  (cd "${backup:?Sicherung aus Schritt 2 fehlt}" && sha256sum -c SHA256SUMS)
  cargo build --release --locked
  cmake -S . -B build/local -DCMAKE_BUILD_TYPE=Release
  cmake --build build/local --parallel 3
  install -Dm755 target/release/rice-manager "$HOME/.local/bin/rice-manager"
  cmake --install build/local --prefix "$HOME/.local"
  hash -r
  type -a rice-manager
  rice-manager --version
)
```

Die Ausgabe muss `0.3.0-beta.1` zeigen. Zeigt ein bestehender Link
`~/.local/bin/rice` bereits auf `rice-manager`, kann er bleiben. Alte
Wrapper und Plugins einzeln prüfen. Das optionale Vim-Plugin liegt nach der
lokalen Installation in `~/.local/share/rice-manager/rice.vim`.

Öffne in der Galerie die Migration, prüfe die Dateiliste und bestätige erst
dann. Alternativ nutze in Bash mit `jq` den folgenden Ablauf. Prüfe den
Bericht vor dem zweiten Block. Die Prüfkennung verhindert die Übernahme
eines inzwischen geänderten Stands.

```bash
(
  set -euo pipefail
  umask 077
  report="${backup:?Sicherung aus Schritt 2 fehlt}/vorschau.json"
  rice-manager migrate --dry-run --json > "$report"
  jq -e '{profiles, current, dirty, pre_migration_backup, undo_backup}' "$report"
)
```

```bash
(
  set -euo pipefail
  report="${backup:?Sicherung aus Schritt 2 fehlt}/vorschau.json"
  id=$(jq -er '.id | select(type == "string" and length > 0)' "$report")
  rice-manager migrate --reviewed "$id"
  rice-manager check
  rice-manager backups
  rice-manager doctor
  rice-manager diff --text
)
```

Bei einer aktiven alten Konfiguration entsteht die Sicherung
`pre-migration`. Ein vorhandener Rückgängig-Schritt aus einem zuvor
zurückgesetzten Dateiprofil wird bei Bedarf als `pre-migration-undo`
erhalten. Die alte Sammlung bleibt bestehen. Prüfe die Textausgabe nur
auf einem privaten Bildschirm.

Wenn du **alle** angezeigten lokalen Änderungen in das aktive Profil
übernehmen willst, führe `rice-manager update` aus. Dadurch wird der
gespeicherte Stand aus den aktuellen Dateien aktualisiert. Prüfe danach
`rice-manager diff` und den Wechselplan erneut. Verwende beim ersten
Wechsel kein `--force`.

## 4. In der entsperrten Sitzung testen

1. Speichere offene Arbeit. Halte ein Terminal mit Zugriff auf die Sicherung
   bereit. Prüfe `rice-manager doctor` auf fehlende Programme für das Ziel.
2. Erstelle mit `rice-manager backup vor-test` eine zusätzliche Sicherung.
   Wähle im Community-Reiter ein Farbprofil und prüfe vor dem Anwenden die
   drei Dateien für Kitty, Waybar und Rofi. Die Apps müssen die Farbdateien
   einbinden, damit die Änderungen sichtbar sind.
3. Überprüfe, dass Fensteraufteilung, Leiste und Hintergrund erhalten
   bleiben. Wähle **Overlay entfernen** oder `rice-manager clear-overlay`.
4. Prüfe mit `rice-manager plan "NAME"` den gewünschten vollständigen
   Wechsel. Ersetze `NAME` durch einen Namen aus `rice-manager list`.
   Prüfe vorab die Tastaturbelegung und den Entsperrweg im Zielprofil.
5. Wechsle über die Galerie oder `rice-manager use "NAME"`. Prüfe Terminal,
   Launcher, Leiste, Wallpaper, Vim, individuelle Sperrbildschirm-Konfiguration
   und `hyprctl configerrors`. Kehre mit `rice-manager undo` zurück.
   Vergleiche den Stand mit `rice-manager diff`.

Ein Profilwechsel darf den Sperrbildschirm des Zielprofils mitbringen.
Teste die Sperre erst, wenn du dich über eine TTY anmelden und im Fehlerfall
zurückkehren kannst. Aktiviere alte Zeitpläne nach erfolgreichem Test neu.
Starte bei jeder Anmeldung `rice-manager session-ready` über den Autostart
deines Desktops. Wenn lokale Änderungen den Timer pausieren, zeigt die Galerie
die betroffenen Pfade unter **Tag und Nacht**.

## 5. Zurückkehren

- Nach einem abgeschlossenen Wechsel hilft `rice-manager undo`. Für den
  gesicherten Anfangszustand prüfe `rice-manager plan --restore pre-migration`
  und verwende in der entsperrten Sitzung `rice-manager restore pre-migration`.
  Sichere zwischenzeitliche eigene Änderungen vorher separat.
- Nach einem abgebrochenen Wechsel hilft `rice-manager recover`. Ohne
  erreichbaren Desktop wechsle etwa mit `Strg+Alt+F3` zur TTY, melde dich
  als derselbe Benutzer an und verwende `rice-manager recover --files-only`.
  Dieser Befehl bearbeitet ein offenes Journal. Lade danach die Sitzung neu.
- Für die Rückkehr zur vorherigen Version deaktiviere den neuen Timer
  gegebenenfalls mit `rice-manager schedule-off`. Beende die grafische
  Sitzung, sichere den aktuellen Stand separat und öffne das unabhängige
  Archiv zunächst in einem leeren Verzeichnis.

Setze nach einem Wechsel zur TTY oder einer neuen Anmeldung zuerst
`backup` auf das in Schritt 2 ausgegebene Verzeichnis. Verwende dazu
`backup='/vollständiger/Pfad/zur/Sicherung'` mit deinem gespeicherten Pfad.

```bash
(
  set -euo pipefail
  umask 077
  cd "${backup:?Sicherung aus Schritt 2 fehlt}"
  sha256sum -c SHA256SUMS
  restore=$(mktemp -d "$PWD/restore-XXXXXXXX")
  tar --acls --xattrs -xpf vorher.tar -C "$restore"
  printf 'Geprüfte Kopie unter %s\n' "$restore"
)
```

Lege den neuen Manager-Speicher beiseite. Stelle die alten Programme,
Links und beide alten Speicher aus der geprüften Kopie gemeinsam wieder
her. Übernimm aus `.config` und den übrigen Verzeichnissen gezielt die
betroffenen Dateien. Vermeide es, neuere persönliche Änderungen zu
überschreiben. Prüfe Version und Tastenkürzel vor der nächsten Anmeldung.
Bei einer Paketinstallation verwende die passende vorherige Paketversion.
Bewahre das Archiv auf, bis der Rückweg überprüft ist.
