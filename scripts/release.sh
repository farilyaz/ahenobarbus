#!/bin/sh
# Publishes the version in Cargo.toml on GitHub: tests, builds, tries the installer, uploads.
# Runs on your own Mac, because GitHub often has no Mac free for hours.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
stop() { echo "release: $1" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || stop "commit your changes first"
git fetch -q origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || stop "push main first"
[ -z "$(git ls-remote --tags origin "v$version")" ] || stop "v$version is already published"
[ "$(sed -n 's/^## //p' CHANGELOG.md | head -1)" = "$version" ] || stop "CHANGELOG.md does not start with $version"
grep -q "\"version\": \"$version\"" .claude-plugin/marketplace.json || stop ".claude-plugin/marketplace.json has another version"
# More at once would starve the jobs that the tests start.
cargo test --locked -- --test-threads 2
scripts/package.sh
# GitHub builds the programs for Linux and Windows, once all of its tests pass for exactly this version.
run=$(gh run list --repo farilyaz/ahenobarbus --workflow ci.yml --commit "$(git rev-parse HEAD)" --limit 1 --json databaseId --jq '.[0].databaseId')
[ -n "$run" ] || stop "GitHub has not tested this version"
gh run watch "$run" --repo farilyaz/ahenobarbus --exit-status --interval 15 >/dev/null || stop "GitHub's tests failed"
gh run download "$run" --repo farilyaz/ahenobarbus --name windows --dir dist
for chip in x86_64 arm64; do
    gh run download "$run" --repo farilyaz/ahenobarbus --name "linux-$chip" --dir dist
    (cd dist && shasum -a 256 -c "aheno-linux-$chip.tar.gz.sha256") || stop "the program for Linux is damaged"
done
(cd dist && tr -d '\r' <aheno-windows-x86_64.exe.sha256 | shasum -a 256 -c -) || stop "the program for Windows is damaged"
scripts/formula.sh

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cp dist/*.tar.xz dist/*.sha256 "$temp/"
AHENO_FROM="file://$temp" AHENO_DIR="$temp/bin" sh install.sh </dev/null | cat
[ "$("$temp/bin/aheno" --version)" = "aheno $version" ] || stop "the installed program has another version"

# Links to files of this repository do not work on the release page.
awk '/^## /{n++} n==1 && !/^## /' CHANGELOG.md |
    sed 's#](docs/#](https://github.com/farilyaz/ahenobarbus/blob/main/docs/#g' >"$temp/notes.md"
# The installers fetch this one after a download from the website, so that GitHub counts those too.
echo "Fetched once per install from aheno.xyz, so the number of downloads includes those." >"$temp/from-aheno.xyz.txt"
gh release create "v$version" "$temp/from-aheno.xyz.txt" dist/*.tar.xz dist/*.tar.gz dist/*.exe dist/*.sha256 install.sh install.ps1 \
    --repo farilyaz/ahenobarbus --target "$(git rev-parse HEAD)" --title "aheno $version" --notes-file "$temp/notes.md"
# The website hands out the same files, which is faster. Its repository is next to this one.
site=${AHENO_SITE:-../site}
if [ -d "$site/dl" ]; then
    git -C "$site" pull -q --ff-only
    cp dist/*.tar.xz dist/*.tar.gz dist/*.exe dist/*.sha256 "$site/dl/"
    cp install.sh install.ps1 "$site/"
    git -C "$site" add dl install.sh install.ps1
    git -C "$site" commit -qm "aheno $version" -- dl install.sh install.ps1
    git -C "$site" push -q
fi
echo "Next, copy dist/aheno.rb to Formula/ in farilyaz/homebrew-tap."
