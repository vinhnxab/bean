# Shared by the two user service controllers. Only read paths, never source secrets.
CONFIG="${BEAN_CONFIG:-$REPO/bean.toml}"
if [[ -z ${BEAN_CONFIG:-} && ! -f $CONFIG ]]; then
  CONFIG="$HOME/.bean/bean.toml"
  if [[ ! -f $CONFIG && -f $HOME/.config/bean/bean.toml ]]; then
    CONFIG="$HOME/.config/bean/bean.toml"
  fi
fi
[[ $CONFIG = /* ]] || CONFIG="$REPO/$CONFIG"

bean_data_dir() {
  local dir
  if [[ ! -f $CONFIG && -z ${BEAN_CONFIG:-} ]]; then
    printf '%s\n' "$HOME/.bean"
    return
  fi
  dir=$(cd "$REPO" && "$REPO/target/release/bean" --config "$CONFIG" config get data.dir --raw) || return 1
  [[ -n $dir && $dir != *$'\n'* ]] || return 1
  [[ $dir = /* ]] || dir="$REPO/$dir"
  printf '%s\n' "$dir"
}

bean_check_paths() {
  local dir="$1" file
  for file in "$HOME/.config/bean/env" "$HOME/.config/bean/mcp-env" "$HOME/.config/bean-streamer/"*; do
    if [[ -e $file ]]; then
      printf 'Review existing integration file: %s\n' "$file" >&2
    fi
  done
  if [[ ! -f $dir/secrets.env ]]; then
    printf 'Missing secret store: %s/secrets.env\n' "$dir" >&2
  fi
  for file in "$CONFIG" "$dir/secrets.env" "$dir/auth.toml" "$dir/settings-state.json"; do
    if [[ -f $file && $(stat -Lc %a -- "$file") != 600 ]]; then
      printf 'Expected mode 0600: %s\n' "$file" >&2
    fi
  done
}
