class Noble < Formula
  desc "HUD terminal workspace for AI coding agents"
  homepage "https://github.com/MertSoylu/noble"
  version "1.16.1"
  license "MIT"

  livecheck do
    url :stable
    strategy :github_latest
  end

  on_macos do
    on_arm do
      url "https://github.com/MertSoylu/noble/releases/download/v1.16.1/noble-macos-aarch64.tar.gz"
      sha256 "b5fe46b81ce0828a38dbfd14acdce79a4e01267f7cf8e3a6fc8ae00621b7413c"
    end
    on_intel do
      url "https://github.com/MertSoylu/noble/releases/download/v1.16.1/noble-macos-x86_64.tar.gz"
      sha256 "d1dcaecd506b1d7a2287143281d5ce6f03e66972ea6c8e6690419e607363e0fb"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/MertSoylu/noble/releases/download/v1.16.1/noble-linux-aarch64.tar.gz"
      sha256 "7931b9bf878e8eef7c042e7d7ca26325a5d4e96ca87dab11300e9f31af4db4c0"
    end
    on_intel do
      url "https://github.com/MertSoylu/noble/releases/download/v1.16.1/noble-linux-x86_64.tar.gz"
      sha256 "9b713980d36722b0941ed69e8b3bb475e86259c5c757147a6fdd39677dd4d689"
    end
  end

  def install
    bin.install "noble"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/noble --version")
  end
end
