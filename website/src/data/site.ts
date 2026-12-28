export interface NavLink {
  label: string;
  href: string;
  external?: boolean;
}

export const SITE = {
  name: 'DroidBridge',
  tagline: 'Your Android phone. Right inside your Mac.',
  description:
    'An open-source macOS Android file manager. Browse your phone, transfer files and manage storage through a native desktop experience.',
  url: 'https://droidbridge.codesec.me',
  repoUrl: 'https://github.com/altafpasha/droidbridge',
  releasesUrl: 'https://github.com/altafpasha/droidbridge/releases',
  rustyfilesRepoUrl: 'https://github.com/gelenmedya/rustyfiles',
  marketplacePrUrl: 'https://github.com/gelenmedya/rustyfiles/pull/7316',
  hostPrUrl: 'https://github.com/gelenmedya/rustyfiles/pull/7290',
  customFeedUrl: 'https://raw.githubusercontent.com/altafpasha/droidbridge/main/addon/addons.json',
  author: 'Altaf Pasha',
  license: 'MIT',
  ogImage: '/images/preview-rustyfiles.png',
  iconImage: '/images/icon.png',
} as const;

export const HEADER_LINKS: NavLink[] = [
  { label: 'Features', href: '/features/' },
  { label: 'How it works', href: '/#how-it-works' },
  { label: 'RustyFiles', href: '/docs/rustyfiles-integration/' },
  { label: 'Documentation', href: '/docs/' },
];

export const DOC_SECTIONS_ORDER = [
  'Start Here',
  'Using DroidBridge',
  'Integrations & Internals',
  'Reference',
] as const;

export interface StaticSearchExtra {
  title: string;
  description: string;
  url: string;
  section: string;
  content: string;
}

export const STATIC_PAGE_SEARCH_ITEMS: StaticSearchExtra[] = [
  {
    title: 'Home — DroidBridge for macOS',
    description: SITE.description,
    url: '/',
    section: 'Overview',
    content:
      'Your Android phone. Right inside your Mac. USB MTP file manager macOS, Apple Silicon, Intel cross-compiled, RustyFiles add-on, 256 KiB streaming, local JSON-RPC 2.0.',
  },
  {
    title: 'Features — Capabilities & Roadmap Status',
    description:
      'Released v0.1.1 capabilities, experimental RustyFiles community add-on details, pending upstream pull requests, and future milestones.',
    url: '/features/',
    section: 'Product',
    content:
      'db-mtp-engine, internal shared storage, SD card when exposed, Copy, Cut, Paste, Rename, Delete, recursive folder transfer, conflict handling, transfer cancellation, ad-hoc signing, coming soon Wi-Fi connect wireless ADB roadmap.',
  },
  {
    title: 'Download DroidBridge v0.1.1 for macOS',
    description:
      'Download official macOS DMG installers and ZIP add-on archives for Apple Silicon (arm64) and Intel (x86_64) with verified SHA-256 checksums.',
    url: '/download/',
    section: 'Releases',
    content:
      'DroidBridge-arm64.dmg DroidBridge-x86_64.dmg droidbridge-0.1.1-macos-arm64.zip droidbridge-0.1.1-macos-x64.zip SHA256SUMS Gatekeeper Open Anyway.',
  },
  {
    title: 'Frequently Asked Questions (FAQ)',
    description:
      'Answers about macOS compatibility, MTP vs ADB, Apple Silicon vs Intel builds, Gatekeeper, RustyFiles integration, privacy, and uninstall.',
    url: '/faq/',
    section: 'Support',
    content:
      'Does DroidBridge use ADB? Wireless transfer? Gatekeeper unidentified developer. ExclusiveAccess MacDroid Image Capture Photos ptpcamerad.',
  },
  {
    title: 'Contributing & Release Engineering',
    description:
      'How to contribute to db-mtp-engine, droidbridge, and droidbridge-window, run tests, package DMGs, and verify hardware.',
    url: '/contributing/',
    section: 'Community',
    content:
      'cargo fmt clippy test package-macos.sh verify-addons-entry.py MIT license security disclosure.',
  },
];
