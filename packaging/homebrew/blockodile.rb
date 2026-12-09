cask "blockodile" do
  version "@VERSION@"
  sha256 "@SHA256@"

  url "https://github.com/pitis/blockodile/releases/download/v#{version}/Blockodile-#{version}-arm64.zip",
      verified: "github.com/pitis/blockodile/"
  name "Blockodile"
  desc "Local coding agent that works your tickets under a policy"
  homepage "https://blockodile.app/"

  depends_on arch: :arm64
  depends_on formula: %w[bash herdr jq node]
  depends_on macos: :ventura

  app "Blockodile.app"
  binary "#{appdir}/Blockodile.app/Contents/Resources/bin/blockodile"

  caveats <<~EOS
    Blockodile isn't signed yet: on first open, allow it in
    System Settings → Privacy & Security.
  EOS
end
