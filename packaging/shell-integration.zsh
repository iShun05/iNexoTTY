# Integración de zsh con iNexoTTY: marca cada orden (OSC 133) y anuncia el
# directorio (OSC 7). Añade a tu ~/.zshrc:
#   source /Applications/iNexoTTY.app/Contents/Resources/shell-integration.zsh
if [[ -o interactive && $TERM_PROGRAM == iNexoTTY && -z ${_inexotty_integration-} ]]; then
  _inexotty_integration=1
  autoload -Uz add-zsh-hook
  _inexotty_precmd() {
    # Un «%» literal en la ruta se escribe como %25.
    printf '\e]133;D\a\e]7;file://%s%s\a\e]133;A\a' "$HOST" "${PWD//\%/%25}"
  }
  _inexotty_preexec() { printf '\e]133;C\a' }
  add-zsh-hook precmd _inexotty_precmd
  add-zsh-hook preexec _inexotty_preexec
fi
