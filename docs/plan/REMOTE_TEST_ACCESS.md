# Remote access to hardware test machines (legion5, jasonyoga)

Prepared 2026-12-15. Access path: VS04 (tailnet IP 100.72.166.101) → Tailscale → OpenSSH on each laptop,
key-only, dedicated key `~/.ssh/id_ed25519_rstest` on VS04 (private half never leaves VS04).

Public key to authorize:

    ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB6Q3A+HRPEbVQex6ZPj+aFjBqVqqqP2HH21Jrrs0AcI reactionstudio-test@vs04

## legion5 (Pop!_OS 26.04), as your normal user

```bash
sudo apt install -y openssh-server
mkdir -p ~/.ssh && chmod 700 ~/.ssh
echo 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB6Q3A+HRPEbVQex6ZPj+aFjBqVqqqP2HH21Jrrs0AcI reactionstudio-test@vs04' >> ~/.ssh/authorized_keys
chmod 600 ~/.ssh/authorized_keys
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin no\n' | sudo tee /etc/ssh/sshd_config.d/10-reactionstudio.conf
sudo sshd -t && sudo systemctl enable --now ssh && sudo systemctl restart ssh
sudo usermod -aG video "$USER"      # camera access from an SSH session (logind only grants it to the desktop seat)
sudo ufw status | grep -q active && sudo ufw allow from 100.72.166.101 to any port 22 proto tcp
```

Log out and back in once (for the `video` group). Microphone access from SSH goes through your running PipeWire
session, so keep your desktop session logged in during hardware tests.

## jasonyoga (Windows 11 ARM64), PowerShell **as Administrator**

```powershell
Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
Set-Service sshd -StartupType Automatic; Start-Service sshd
$k = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB6Q3A+HRPEbVQex6ZPj+aFjBqVqqqP2HH21Jrrs0AcI reactionstudio-test@vs04'
# If your account is an administrator (typical):
Add-Content -Path C:\ProgramData\ssh\administrators_authorized_keys -Value $k
icacls C:\ProgramData\ssh\administrators_authorized_keys /inheritance:r /grant "Administrators:F" /grant "SYSTEM:F"
# (If it is NOT an administrator, instead append $k to $env:USERPROFILE\.ssh\authorized_keys)
$c = 'C:\ProgramData\ssh\sshd_config'
(Get-Content $c) -replace '^#?PasswordAuthentication .*','PasswordAuthentication no' | Set-Content $c
Restart-Service sshd
Get-NetFirewallRule -Name OpenSSH-Server-In-TCP | Set-NetFirewallRule -RemoteAddress 100.72.166.101
New-ItemProperty -Path HKLM:\SOFTWARE\OpenSSH -Name DefaultShell -Value 'C:\Program Files\PowerShell\7\pwsh.exe' -PropertyType String -Force   # only if PowerShell 7 is installed; otherwise skip
```

Also: Settings → Privacy & security → Camera → "Let desktop apps access your camera" = On; same under Microphone.

Windows runs SSH sessions without access to your desktop, so camera/mic/GUI tests will be started inside your
logged-in session through a scheduled task (`schtasks /IT`). Whether a plain SSH session can open the camera is
**not verified**; it will be checked on first connection.

## Both machines during test runs
- Plugged in, lid open (webcam), sleep on AC disabled (Windows: `powercfg /change standby-timeout-ac 0`).
- Logged in to the desktop.
- legion5 had ~3.3 GB free RAM when measured: close heavy apps before long recording tests.

## Undo
- legion5: delete the `reactionstudio-test@vs04` line from `~/.ssh/authorized_keys`; optionally `sudo systemctl disable --now ssh`.
- jasonyoga: delete the line from `administrators_authorized_keys`; `Stop-Service sshd; Set-Service sshd -StartupType Disabled`.

## Connection status

- 2026-12-15 **legion5: verified.** `ssh -i ~/.ssh/id_ed25519_rstest legion5@legion5` works. In `video` group; /dev/video0, /dev/video1;
  PipeWire socket at /run/user/1000/pipewire-0; Wayland `wayland-1`. Mics: Ryzen analog, Plantronics Poly BT700 (Bluetooth).
  System ffmpeg 8.0.1 with libx264, h264_nvenc, av1_nvenc, *_vaapi, *_qsv. RTX 5060 Laptop visible to nvidia-smi.
  ~3.5 GiB RAM available, 545 GB disk free. v4l2-ctl not installed.
- 2026-12-15 (first try) jasonyoga: TCP 22 timed out.
- 2026-12-15 **jasonyoga: verified** after owner fix. `ssh -i ~/.ssh/id_ed25519_rstest jason@jasonyoga` works; default shell cmd.exe
  (send PowerShell as `-EncodedCommand`). Account `jason` is **not an administrator**. ARM64, Windows build 26100.
  Camera: Qualcomm Spectra 695 ISP; DirectShow lists "QC Front Camera". Mic: "Varios micrófonos (Qualcomm Aqstic ACX)".
  Camera/mic privacy: Allow for desktop apps. Desktop session: jason on console (active).
  Tools: Rust 1.99.1 aarch64-pc-windows-msvc, VS Build Tools 2022 with VC ARM64 tools, Node, PowerShell 7, git, WebView2 159,
  FFmpeg 9.1 gyan.dev full_build (shared) with libx264, *_mf, *_d3d12va (inferred: x64 build running under emulation).
  On battery when checked (BatteryStatus=1); AC sleep timeout 3600 s. Camera not opened yet (enumeration only).
