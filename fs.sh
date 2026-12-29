if [[ $- == *i* ]]; then
  # To be decided
  # export FA_HOME="${FA_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/fa}"
  # export FA_CONFIG="${FA_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/fa}"

  _FA_RED=$'\033[31m'
  _FA_GREEN=$'\033[32m'
  _FA_RESET=$'\033[0m'

  fa_pre_check() {
    local label="$1" prog="$2" path
    if path=$(type -P "$prog"); then
      printf '%s%-10s %s%s\n' "$_FA_GREEN" "$label" "$path" "$_FA_RESET"
    else
      printf '%s%-10s not found%s\n' "$_FA_RED" "$label" "$_FA_RESET"
      return 1
    fi
  }

  fa_check_tools() {
    local rc=0
    fa_pre_check "R" "Rscript" || rc=1
    fa_pre_check "Python" "python3" || rc=1
    fa_pre_check "Quarto" "quarto" || rc=1
    return "$rc"
  }

  # like pushd, use for fa watch, std::env::var("FA_JOB_CWD"),
  fa_on_cd() {
    if [[ -f entry.R || -f entry.py ]]; then
      export FA_JOB_CWD=$PWD
      export FA_LAST_JOB_CWD=$PWD
    else
      unset FA_JOB_CWD
    fi
  }

  fa_prompt_hook() {
    local rc=$?
    if [[ $PWD != "${_FA_LAST_PWD-}" ]]; then
      _FA_LAST_PWD=$PWD
      fa_on_cd
    fi
    return "$rc"
  }

  # run a command before each prompt
  if [[ -z ${_FA_HOOK_INSTALLED-} ]]; then
    _FA_HOOK_INSTALLED=1
    if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == "declare -a"* ]]; then
      PROMPT_COMMAND+=(fa_prompt_hook)
    else
      # shellcheck disable=SC2178
      PROMPT_COMMAND="${PROMPT_COMMAND:+${PROMPT_COMMAND%;}; }fa_prompt_hook"
    fi
  fi
fi
