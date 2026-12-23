// The programs of the made-up PC: everyday ones, each with its own way of using the network.
// Hosts are the programs' real ones or on documentation addresses (RFC 5737).

export interface Flow {
  host: string | null;
  ip: string;
  port: number;
  kind: string;
  transport: "tcp" | "udp";
  scope: "internet" | "local";
  /** Share of the program's traffic. All of a program's add up to 1. */
  part: number;
}

export interface Program {
  app: string;
  name: string;
  /** Typical speed in Mbps. */
  down: number;
  up: number;
  /** How the traffic comes: a long download, page loads, an even flow, or now and then. */
  shape: "bulk" | "bursts" | "steady" | "rare";
  /** Of its letter icon. */
  tint: string;
  pid: number;
  /** Who signed it, `null` for nobody. */
  signer: string | null;
  flows: Flow[];
}

const net = (host: string | null, ip: string, part: number, kind = "HTTPS", port = 443): Flow => ({
  host,
  ip,
  port,
  kind,
  transport: kind === "QUIC" || kind === "DNS" || kind === "SSDP" || kind === "mDNS" || kind === "STUN" ? "udp" : "tcp",
  scope: /^(10\.|192\.168\.|224\.|239\.)/.test(ip) ? "local" : "internet",
  part,
});

export const PROGRAMS: Program[] = [
  {
    app: "c:\\program files\\google\\chrome\\application\\chrome.exe",
    name: "Google Chrome",
    down: 13,
    up: 0.9,
    shape: "bursts",
    tint: "#C5402B",
    pid: 9204,
    signer: "Google LLC",
    flows: [
      net("rr3---sn-ntq7yned.googlevideo.com", "203.0.113.200", 0.5, "QUIC"),
      net("www.youtube.com", "203.0.113.88", 0.12, "QUIC"),
      net("en.wikipedia.org", "198.51.100.61", 0.08),
      net("fonts.gstatic.com", "203.0.113.9", 0.05),
      net("www.bbc.co.uk", "198.51.100.12", 0.14),
      net("dns.google", "8.8.8.8", 0.01, "DNS", 53),
      net("nas.local", "192.168.1.20", 0.1, "HTTP", 80),
    ],
  },
  {
    app: "c:\\program files\\microsoft onedrive\\onedrive.exe",
    name: "Microsoft OneDrive",
    down: 0.4,
    up: 6.5,
    shape: "steady",
    tint: "#1467B8",
    pid: 7412,
    signer: "Microsoft Corporation",
    flows: [
      net("eastus-1.contentsync.onedrive.com", "198.51.100.150", 0.9),
      net("skyapi.onedrive.live.com", "198.51.100.42", 0.1),
    ],
  },
  {
    app: "c:\\windows\\system32\\svchost.exe",
    name: "Host Process for Windows Services",
    down: 11,
    up: 0.15,
    shape: "bulk",
    tint: "#4B6B7C",
    pid: 1884,
    signer: "Microsoft Windows Publisher",
    flows: [
      net("download.windowsupdate.com", "198.51.100.77", 0.86, "HTTP", 80),
      net("dl.delivery.mp.microsoft.com", "198.51.100.78", 0.1),
      net(null, "239.255.255.250", 0.02, "SSDP", 1900),
      net(null, "224.0.0.251", 0.02, "mDNS", 5353),
    ],
  },
  {
    app: "c:\\program files\\windowsapps\\msteams_25306.804_x64\\ms-teams.exe",
    name: "Microsoft Teams",
    down: 2.7,
    up: 1.9,
    shape: "steady",
    tint: "#5558AF",
    pid: 15220,
    signer: "Microsoft Corporation",
    flows: [
      net("worldaz.tr.teams.microsoft.com", "203.0.113.113", 0.92, "STUN", 3478),
      net("teams.microsoft.com", "203.0.113.114", 0.08),
    ],
  },
  {
    app: "c:\\users\\sam\\appdata\\roaming\\spotify\\spotify.exe",
    name: "Spotify",
    down: 1.4,
    up: 0.05,
    shape: "bursts",
    tint: "#1C8A4A",
    pid: 11872,
    signer: "Spotify AB",
    flows: [
      net("audio-fa.scdn.co", "198.51.100.201", 0.92),
      net("ap-gew4.spotify.com", "198.51.100.202", 0.06, "Other", 4070),
      net("living-room-speaker.local", "192.168.1.31", 0.02, "HTTP", 8008),
    ],
  },
  {
    app: "c:\\program files\\dropbox\\client\\dropbox.exe",
    name: "Dropbox",
    down: 0.2,
    up: 1.5,
    shape: "bursts",
    tint: "#0D5FD0",
    pid: 6120,
    signer: "Dropbox, Inc",
    flows: [net("block.dropbox.com", "203.0.113.150", 0.95), net("notify.dropbox.com", "203.0.113.151", 0.05)],
  },
  {
    app: "c:\\program files\\microsoft office\\root\\office16\\outlook.exe",
    name: "Microsoft Outlook",
    down: 0.7,
    up: 0.25,
    shape: "bursts",
    tint: "#0F5EA8",
    pid: 13208,
    signer: "Microsoft Corporation",
    flows: [net("outlook.office365.com", "203.0.113.60", 1)],
  },
  {
    app: "c:\\program files\\windowsapps\\microsoft.windows.photos_2026.11120.1001.0_x64__8wekyb3d8bbwe\\photos.exe",
    name: "Microsoft Photos",
    down: 1.8,
    up: 0.4,
    shape: "steady",
    tint: "#8A4FA0",
    pid: 14996,
    signer: "Microsoft Corporation",
    flows: [net("photos.onedrive.com", "198.51.100.43", 1)],
  },
  {
    app: "c:\\program files\\videolan\\vlc\\vlc.exe",
    name: "VLC media player",
    down: 2.4,
    up: 0.02,
    shape: "rare",
    tint: "#C46A12",
    pid: 17004,
    signer: "VideoLAN",
    flows: [net("nas.local", "192.168.1.20", 1, "SMB", 445)],
  },
  {
    app: "c:\\program files\\adobe\\acrobat dc\\acrobat\\acrobat.exe",
    name: "Adobe Acrobat",
    down: 0.3,
    up: 0.05,
    shape: "rare",
    tint: "#A3231F",
    pid: 12044,
    signer: "Adobe Inc.",
    flows: [net("acroipm2.adobe.com", "198.51.100.90", 1)],
  },
  {
    app: "c:\\users\\sam\\appdata\\local\\temp\\sync-helper.exe",
    name: "sync-helper",
    down: 0.02,
    up: 0.35,
    shape: "rare",
    tint: "#5F6468",
    pid: 18320,
    signer: null,
    flows: [net(null, "192.0.2.44", 1, "Other", 8443)],
  },
];
