" Optional Rice Manager integration. The live configuration stays in vimrc.
if exists('g:loaded_rice_manager') || !exists('*json_decode') | finish | endif
let g:loaded_rice_manager = 1
let s:dir = (empty($XDG_DATA_HOME) ? expand('~/.local/share') : $XDG_DATA_HOME) . '/rice-manager/'
let s:last = ''
let s:previous = get(g:, 'colors_name', 'default')

function! s:refresh(force) abort
  if !filereadable(s:dir.'vim.json') || exists('s:busy') | return | endif
  let s:busy = 1
  try
    let raw = join(readfile(s:dir.'vim.json'), "\n")
    if !a:force && raw ==# s:last | return | endif
    let info = json_decode(raw)
    let name = get(info, 'name', v:null)
    let colors = get(info, 'palette', [])
    let script = get(info, 'vim', v:null)
    if type(name) != v:t_string || (type(script) != v:t_string && len(colors) != 6)
      if exists('g:rice_vim_profile')
        execute 'colorscheme '.fnameescape(s:previous)
        unlet! g:rice_vim_profile g:rice_vim_source
      endif
    elseif type(script) == v:t_string && script =~# '^[a-f0-9]\{64}$'
      let custom = s:dir.'objects/'.script
      if getftype(custom) !=# 'file' | throw 'Invalid Vim object' | endif
      execute 'source '.fnameescape(custom)
      let g:rice_vim_source = custom
      let g:rice_vim_profile = name
    else
      if len(colors) != 6 || !empty(filter(copy(colors), 'type(v:val) != v:t_string || v:val !~# "^#\\x\\{6}$"'))
        throw 'Invalid Rice palette'
      endif
      let [bg, fg, a, b, c, d] = colors
      let palette = {
            \ 'Normal':[fg,bg], 'NormalNC':[fg,bg], 'Visual':[bg,c],
            \ 'StatusLine':[bg,a], 'StatusLineNC':[fg,bg], 'LineNr':[c,bg],
            \ 'CursorLineNr':[a,bg], 'Pmenu':[fg,bg], 'PmenuSel':[bg,a],
            \ 'Search':[bg,b], 'ErrorMsg':[d,bg], 'WarningMsg':[b,bg],
            \ 'Comment':[c,bg], 'String':[a,bg], 'Constant':[b,bg],
            \ 'Function':[c,bg], 'Identifier':[fg,bg], 'Statement':[a,bg],
            \ 'Type':[b,bg], 'PreProc':[d,bg], 'Special':[c,bg],
            \ 'Directory':[a,bg], 'MatchParen':[bg,a]}
      for [group, pair] in items(palette)
        execute 'highlight '.group.' guifg='.pair[0].' guibg='.pair[1]
      endfor
      let g:colors_name='rice'
      let g:rice_vim_profile=name
      let g:rice_vim_source='palette'
    endif
    let s:last=raw
    redraw
  catch
    echohl WarningMsg | echomsg 'Rice Manager: '.v:exception | echohl None
  finally
    unlet! s:busy
  endtry
endfunction

command! RiceReload call <SID>refresh(1)
augroup rice_manager
  autocmd!
  autocmd FocusGained,BufEnter * call <SID>refresh(0)
augroup END
call s:refresh(1)
if exists('*timer_start')
  let s:timer=timer_start(1000,{_ -> s:refresh(0)},{'repeat': -1})
endif
