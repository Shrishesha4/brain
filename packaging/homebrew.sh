#!/bin/bash
# Writes the Homebrew files for the package that packaging/build.sh made: the program with its service, and the app.
#   packaging/homebrew.sh ../homebrew-tap
set -euo pipefail
tap=$(cd "${1:?name the folder of the tap}" && pwd)
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sum=$(shasum -a 256 "build/brain-$version-macos-arm64.zip" | cut -d' ' -f1)
mkdir -p "$tap/Formula" "$tap/Casks"

cat >"$tap/Formula/brain.rb" <<FORMULA
class Brain < Formula
  desc "Shared memory for all your coding agents"
  homepage "https://github.com/Shrishesha4/brain"
  url "https://github.com/Shrishesha4/brain/releases/download/v$version/brain-$version-macos-arm64.zip"
  sha256 "$sum"
  license "MIT"

  livecheck do
    url :stable
    regex(/^v?(\d+(?:\.\d+)+(?:-[a-z]+\.\d+)?)\$/i)
    strategy :github_releases do |json, regex|
      json.filter_map { |release| release["tag_name"]&.[](regex, 1) unless release["draft"] }
    end
  end

  depends_on arch: :arm64
  depends_on macos: :ventura

  def install
    bin.install "brain"
    doc.install "THIRD-PARTY.txt"
  end

  # The same name as with install.sh, so that there is never a second one.
  service do
    name macos: "fyi.shesha.brain"
    run [opt_bin/"brain", "serve"]
    keep_alive successful_exit: false
    throttle_interval 30
    process_type :background
    error_log_path var/"log/brain.log"
  end

  def caveats
    <<~EOS
      Connect your agents, for example:
        claude mcp add --scope user brain -- #{opt_bin}/brain mcp
        codex mcp add brain -- #{opt_bin}/brain mcp

      If you installed Brain with install.sh before, take that off first:
        ./install.sh --remove
      Your notes and the search index stay.
    EOS
  end

  test do
    ENV["BRAIN_HOME"] = testpath
    assert_match version.to_s, shell_output("#{bin}/brain --version")
    assert_match "not running", shell_output("#{bin}/brain status")
  end
end
FORMULA

cat >"$tap/Casks/brain-app.rb" <<CASK
cask "brain-app" do
  version "$version"
  sha256 "$sum"

  url "https://github.com/Shrishesha4/brain/releases/download/v#{version}/brain-#{version}-macos-arm64.zip"
  name "Brain"
  desc "Shared memory for all your coding agents"
  homepage "https://github.com/Shrishesha4/brain"

  livecheck do
    url :url
    regex(/^v?(\d+(?:\.\d+)+(?:-[a-z]+\.\d+)?)\$/i)
    strategy :github_releases do |json, regex|
      json.filter_map { |release| release["tag_name"]&.[](regex, 1) unless release["draft"] }
    end
  end

  depends_on arch: :arm64
  depends_on formula: "shrishesha4/tap/brain"
  depends_on macos: :ventura

  app "brain-#{version}-macos-arm64/Brain.app"

  uninstall quit: "fyi.shesha.brain"

  zap trash: [
    "~/Library/Application Support/brain",
    "~/Library/Caches/fyi.shesha.brain",
    "~/Library/Preferences/fyi.shesha.brain.plist",
    "~/Library/WebKit/fyi.shesha.brain",
  ]

  caveats <<~EOS
    Start the service, now and at every login:
      brew services start shrishesha4/tap/brain

    Brain isn't notarized by Apple. If macOS stops the app the first time you open it, allow it in
    System Settings > Privacy & Security > Open Anyway.
  EOS
end
CASK
echo "wrote $tap/Formula/brain.rb and $tap/Casks/brain-app.rb for $version"
