#!/bin/sh
# Writes the Homebrew formula to dist/aheno.rb, for the packed files that are there.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
from="https://github.com/farilyaz/ahenobarbus/releases/download/v$version"
sum() { cut -d' ' -f1 "dist/aheno-$1.sha256"; }
for file in arm64.tar.xz x86_64.tar.xz linux-arm64.tar.gz linux-x86_64.tar.gz; do
    [ -s "dist/aheno-$file.sha256" ] || { echo "dist/aheno-$file.sha256 is missing" >&2; exit 1; }
done
cat >dist/aheno.rb <<RUBY
class Aheno < Formula
  desc "Load balancer for AI agents that keeps your computer responsive"
  homepage "https://github.com/farilyaz/ahenobarbus"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "$from/aheno-arm64.tar.xz"
      sha256 "$(sum arm64.tar.xz)"
    else
      url "$from/aheno-x86_64.tar.xz"
      sha256 "$(sum x86_64.tar.xz)"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "$from/aheno-linux-arm64.tar.gz"
      sha256 "$(sum linux-arm64.tar.gz)"
    else
      url "$from/aheno-linux-x86_64.tar.gz"
      sha256 "$(sum linux-x86_64.tar.gz)"
    end
  end

  def install
    bin.install "aheno"
    generate_completions_from_executable(bin/"aheno", "completions")
  end

  def caveats
    <<~EOS
      Turn it on. It asks one question:
        aheno setup
      Before you uninstall, turn it off:
        aheno uninstall
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/aheno --version")
  end
end
RUBY
