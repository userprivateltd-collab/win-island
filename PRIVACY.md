# Privacy Policy for Win Island

**Effective Date:** December 13, 2026  
**Developer:** Gradient Labs.

## 1. Overview
Win Island ("the App") is a desktop utility developed by Gradient Labs. We respect your privacy and are committed to transparency. Win Island operates entirely locally on your Windows device and does not collect, transmit, sell, or share your personal data.

## 2. Information Accessed Locally (On-Device Only)
To provide its Dynamic Island overlay features, Win Island accesses the following Windows system information strictly in local memory on your device:

- **Media Playback Information:** Reads active media session metadata (track title, artist, album artwork, playback status, and timeline progress) via Windows Global System Media Transport Controls solely to display playback status and send user-initiated media commands (play/pause, skip, seek, or focus the media app).
- **Windows Notifications:** If notifications are enabled, reads active Windows toast notifications via the Windows `UserNotificationListener` API solely to display notification banners and cards locally, dismiss alerts, or open the originating application when clicked.
- **Audio Output & Volume:** Reads available audio playback endpoints and current volume/mute state via Windows Core Audio APIs solely to display volume levels and allow switching output devices or adjusting volume.
- **Display & Window State:** Checks active monitor bounds, DPI scale, and fullscreen window state locally to position the overlay and optionally auto-hide during fullscreen apps or games.

None of the information above is logged to external servers, recorded, or transmitted off your device.

## 3. Local Storage & System Settings
- **Preferences:** Your customization settings are saved locally on your device in `%APPDATA%\win_island\config.ini`.
- **Startup Option:** If you enable "Start with Windows," the App adds a standard startup entry under your current Windows user registry key (`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`). You can disable this at any time in Settings or Windows Task Manager.

## 4. Data Collection, Analytics, and Third-Party Services
- Win Island does not collect personal information, usage analytics, advertising identifiers, or telemetry.
- Win Island does not contain third-party ad networks or tracking SDKs.
- **External Links:** The "About" section contains links to the Gradient Labs website (https://gradientlabs-page.vercel.app/) and Instagram ([@gradient.ue](https://www.instagram.com/gradient.ue?fqnt=OGJsejN1anZlajBk)). Opening these links launches your default web browser and is subject to the privacy policies of those respective websites.

## 5. Children's Privacy
Win Island does not knowingly collect any personal information from anyone, including children under the age of 13.

## 6. Changes to This Privacy Policy
If future updates introduce features that change how data is handled, this Privacy Policy will be updated before those changes take effect.

## 7. Contact Us
If you have any questions about this Privacy Policy or Win Island, please contact **Gradient Labs.** via:
- Website: https://gradientlabs-page.vercel.app/
- Instagram: https://www.instagram.com/gradient.ue?fqnt=OGJsejN1anZlajBk
