# Integración de bash con iNexoTTY: marca cada orden (OSC 133) y anuncia el
# directorio (OSC 7). Añade a tu ~/.bashrc:
#   source /ruta/a/shell-integration.bash
if [[ $- == *i* && $TERM_PROGRAM == iNexoTTY && -z ${_inexotty_integration-} ]]; then
  _inexotty_integration=1
  _inexotty_precmd() {
    # Un «%» literal en la ruta se escribe como %25.
    printf '\e]133;D\a\e]7;file://%s%s\a\e]133;A\a' "${HOSTNAME:-}" "${PWD//%/%25}"
  }
  PROMPT_COMMAND="_inexotty_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
fi
