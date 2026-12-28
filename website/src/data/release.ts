export interface ReleaseAsset {
  name: string;
  arch: 'Apple Silicon (arm64)' | 'Intel (x86_64)';
  kind: 'DMG Installer' | 'RustyFiles Add-on ZIP';
  url: string;
  sizeBytes: number;
  sizeFormatted: string;
  sha256: string;
  verifiedRuntime: string;
}

export const LATEST_RELEASE = {
  version: '0.1.1',
  tag: 'v0.1.1',
  publishedAt: '2026-12-28T15:55:16Z',
  publishedDateLabel: 'December 28, 2026',
  releaseUrl: 'https://github.com/altafpasha/droidbridge/releases/tag/v0.1.1',
  workflowRunUrl: 'https://github.com/altafpasha/droidbridge/actions/runs/52325574485',
  sha256SumsUrl: 'https://github.com/altafpasha/droidbridge/releases/download/v0.1.1/SHA256SUMS',
  minMacos: 'macOS 13.0 Ventura or newer',
  signingNote:
    'Community builds are ad-hoc signed without an Apple Developer ID notarization ticket.',
  assets: [
    {
      name: 'DroidBridge-arm64.dmg',
      arch: 'Apple Silicon (arm64)',
      kind: 'DMG Installer',
      url: 'https://github.com/altafpasha/droidbridge/releases/download/v0.1.1/DroidBridge-arm64.dmg',
      sizeBytes: 9587204,
      sizeFormatted: '9.14 MiB',
      sha256: 'f541d053d6d27979036feec51d491ee6b73b493df0fcf40375595f041c2960e7',
      verifiedRuntime: 'Tested on Apple Silicon macOS with physical OnePlus 13R (USB MTP)',
    },
    {
      name: 'DroidBridge-x86_64.dmg',
      arch: 'Intel (x86_64)',
      kind: 'DMG Installer',
      url: 'https://github.com/altafpasha/droidbridge/releases/download/v0.1.1/DroidBridge-x86_64.dmg',
      sizeBytes: 10156357,
      sizeFormatted: '9.69 MiB',
      sha256: 'de3a2131558c60cbd5f66080ac97be1c6a8ad96b95ee958865e2c355c33a3927',
      verifiedRuntime: 'Built cleanly on macOS CI; x86_64 structural & DMG checksum verified (not hardware-executed on Intel Mac)',
    },
    {
      name: 'droidbridge-0.1.1-macos-arm64.zip',
      arch: 'Apple Silicon (arm64)',
      kind: 'RustyFiles Add-on ZIP',
      url: 'https://github.com/altafpasha/droidbridge/releases/download/v0.1.1/droidbridge-0.1.1-macos-arm64.zip',
      sizeBytes: 8929949,
      sizeFormatted: '8.52 MiB',
      sha256: 'f969ff6456614ae4d3fd0000bad9832c8aea5d9844c102e5906cec0ea37163e6',
      verifiedRuntime: 'Verified live via RustyFiles RF_ADDONS_MANIFEST install, RPC, & uninstall',
    },
    {
      name: 'droidbridge-0.1.1-macos-x64.zip',
      arch: 'Intel (x86_64)',
      kind: 'RustyFiles Add-on ZIP',
      url: 'https://github.com/altafpasha/droidbridge/releases/download/v0.1.1/droidbridge-0.1.1-macos-x64.zip',
      sizeBytes: 9510993,
      sizeFormatted: '9.07 MiB',
      sha256: '79df597a2a623442323d227f915b2424b3b677d3eb57f27ca376955b0581beff',
      verifiedRuntime: 'Built on macOS-15 Intel CI; ZIP layout & SHA-256 verified',
    },
  ] satisfies ReleaseAsset[],
  highlights: [
    'Cross-transport Copy, Cut, Paste, Rename, Delete, recursive folder transfers, and conflict prompts (Replace, Keep Both, Skip, Cancel) between Mac and Android USB MTP.',
    'Reproducible compressed macOS DMG installers (DroidBridge-arm64.dmg & DroidBridge-x86_64.dmg) with /Applications shortcut and SHA256SUMS.',
    'RustyFiles community add-on manifest synced to github-actions[bot] CI release archives, plus upstream marketplace PR (#7316) and native host integration PR (#7290).',
    'Loopback 127.0.0.1 JSON-RPC 2.0 daemon with atomic 0600 rpc.json discovery, constant-time 256-bit bearer tokens, and Host/Origin CSRF protection.',
  ],
} as const;
