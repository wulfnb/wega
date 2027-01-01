#!/bin/sh
# Sparse, shallow checkout of the web platform tests at the pinned commit: checkout.sh DIR
set -eu
commit=$(cat "$(dirname "$0")/WPT_COMMIT")
mkdir -p "$1"
cd "$1"
[ -d .git ] || git init -q
git remote get-url origin >/dev/null 2>&1 ||
  git remote add origin https://github.com/web-platform-tests/wpt.git
git sparse-checkout init --no-cone
printf '%s\n' /resources/ /fonts/ /images/ /common/ /css/support/ /css/reference/ \
  '/css/*/support/' '/css/*/resources/' '/css/CSS2/*/support/' /css/selectors/ /css/css-cascade/ \
  /css/css-color/ /css/css-values/ /css/mediaqueries/ /css/css-conditional/ /css/css-variables/ \
  /css/css-logical/ /css/css-flexbox/ /css/css-grid/ /css/CSS2/floats/ /css/CSS2/floats-clear/ \
  /css/CSS2/tables/ /css/css-backgrounds/ /css/css-display/ /css/css-sizing/ /css/css-position/ \
  /css/CSS2/reference/ /css/css-fonts/ /css/css-tables/ /css/cssom/ > .git/info/sparse-checkout
git fetch -q --depth 1 --filter=blob:none origin "$commit"
git checkout -q --detach "$commit"
