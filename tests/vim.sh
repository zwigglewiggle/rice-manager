#!/bin/sh
set -eu
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
export HOME=$sandbox XDG_CONFIG_HOME=$sandbox/config XDG_DATA_HOME=$sandbox/data
export RICE_TEST_PLUGIN="$PWD/integrations/rice.vim"
"$1" import community/tidal
"$1" use 'Tidal Glass'
cat > "$HOME/check.vim" <<'VIM'
set termguicolors
execute 'source '.fnameescape($RICE_TEST_PLUGIN)
call assert_equal('Tidal Glass',g:rice_vim_profile)
call assert_equal('palette',g:rice_vim_source)
call assert_equal('#112339',synIDattr(hlID('Normal'),'bg#','gui'))
if !empty(v:errors) | call writefile(v:errors,'/dev/stderr') | cquit | endif
qa!
VIM
vim -Nu NONE -i NONE -n -es -S "$HOME/check.vim"
echo 'let g:custom_rice = 1' > "$HOME/custom.vim"
"$1" save Demo --wm generic --vim "$HOME/custom.vim" kitty/
"$1" use Demo
vim -Nu NONE -i NONE -n -es -c 'execute "source ".fnameescape($RICE_TEST_PLUGIN)' -c 'if !get(g:,"custom_rice",0) | cquit | endif' -c 'qa!'
echo 'Vim palette and override passed'
