use super::session::{LIVE, Stack};
pub const LUA: &str = ".config/hypr/hyprland.lua";
pub const CONF: &str = ".config/illogical-impulse/config.json";
pub const GEN: &str = ".local/state/quickshell/user/generated";

pub fn managed(stack: &Stack) -> Vec<(String, bool)> {
    let mut dirs:Vec<String>="hypr matugen Kvantum kitty foot fuzzel fontconfig kde-material-you-colors wlogout cava zshrc.d".split_whitespace().map(|n|format!(".config/{n}")).collect();
    dirs.extend([GEN.into(), ".local/share/konsole".into()]);
    let mut files:Vec<String>="gtk-3.0/gtk.css gtk-4.0/gtk.css gtk-3.0/settings.ini gtk-4.0/settings.ini gtkrc gtkrc-2.0 kdeglobals darklyrc konsolerc starship.toml fish/config.fish".split_whitespace().map(|n|format!(".config/{n}")).collect();
    for v in ["Dark", "Light"] {
        for suffix in ["", "2", "_darker_titlebar", "_darker_titlebar2"] {
            files.push(format!(
                ".local/share/color-schemes/MaterialYou{v}{suffix}.colors"
            ));
        }
    }
    if stack.ii() {
        dirs.extend([
            ".config/quickshell/ii".into(),
            ".config/illogical-impulse/actions".into(),
        ]);
        files.push(CONF.into());
    } else {
        dirs.push(LIVE.into());
    }
    dirs.into_iter()
        .map(|d| (d, true))
        .chain(files.into_iter().map(|f| (f, false)))
        .collect()
}
