# Comandos de Lyric Voice Sync

Ejecutá los comandos en PowerShell desde la raíz del proyecto, salvo donde se indique. Para Android necesitás el SDK, un JDK configurado para Gradle y ADB disponible en la terminal. Los flujos completos están en [AGENT.md](AGENT.md).

## Git y versiones

| Comando | Para qué sirve |
| --- | --- |
| `git status --short --branch` | Ver la rama actual y los cambios pendientes. |
| `git diff` | Revisar cambios locales. |
| `git diff --cached` | Revisar lo que entrará en el próximo commit. |
| `git log -5 --oneline` | Ver los últimos commits. |
| `git branch -vv` | Ver ramas locales y sus ramas remotas de seguimiento. |
| `git fetch origin --tags` | Actualizar las referencias de GitHub y descargar tags. |
| `git switch --detach v0.0.1-beta` | Abrir la versión funcional del commit `0b1108e`. Guardá primero los cambios que quieras conservar. |
| `git switch codex/analisis-cancion-desde-audio` | Volver a la rama experimental. |
| `git add -A` | Preparar todos los cambios pendientes para un commit. |
| `git commit -m "Descripción del cambio"` | Guardar los cambios preparados. |
| `git push origin HEAD` | Subir la rama actual. Ejecutalo estando en una rama. |
| `git tag --list` | Listar tags locales. |

## Dependencias y verificación

| Comando | Para qué sirve |
| --- | --- |
| `npm ci` | Instalar las versiones de `package-lock.json`. |
| `npx --no-install tsc --noEmit` | Comprobar tipos sin generar archivos. |
| `node scripts/replay-matching.cjs` | Reproducir casos de reconocimiento para probar el seguimiento de letra desde la PC. |
| `git diff --check` | Detectar espacios sobrantes y marcadores de conflicto en los cambios. |

En `v0.0.1-beta` y en la rama experimental recién creada, `replay-matching.cjs` se detiene en una aserción del ejemplo con acordes. El comando sigue disponible para diagnosticar el caso.

## Desarrollo con Expo y Metro

| Comando | Para qué sirve |
| --- | --- |
| `npm run android:pixel` | Abrir el Pixel_9 con la configuración de audio de esta PC y redirigir el puerto 8081. |
| `npm start -- --port 8081` | Iniciar Metro. Dejá esta terminal abierta mientras usás la app Dev. |
| `npm start -- --port 8081 --clear` | Iniciar Metro y limpiar su caché. Cerrá antes el Metro anterior con Ctrl+C en su terminal. |
| `npm run android -- --device` | Compilar, instalar y abrir Dev en el dispositivo que elijas, con Expo gestionando Metro. |
| `npm run android -- --device --no-bundler` | Compilar e instalar Dev cuando Metro ya está abierto. |
| `npm run web` | Iniciar la versión web de Expo. |
| `npm run ios` | Compilar y ejecutar en iOS desde macOS con Xcode. |

Cerrar Dev en Android deja Metro activo en Windows. Para saber qué proceso tiene abierto el puerto, usá `Get-NetTCPConnection -LocalPort 8081 -State Listen`. Si cambiaste de rama, reiniciá Metro desde la versión que querés probar.

## ADB, dispositivos y logs

Reemplazá `SERIAL` por el identificador que muestra `adb devices -l`. El Pixel suele aparecer como `emulator-5554`.

| Comando | Para qué sirve |
| --- | --- |
| `adb start-server` | Iniciar el servidor ADB. |
| `adb devices -l` | Ver los dispositivos y emuladores conectados. |
| `adb -s SERIAL reverse tcp:8081 tcp:8081` | Conectar Dev con Metro por ADB. |
| `adb -s SERIAL reverse --list` | Ver las redirecciones activas. |
| `adb -s SERIAL shell df -h /data` | Revisar el espacio disponible en Android. |
| `adb -s SERIAL shell getprop ro.product.cpu.abilist` | Ver las arquitecturas admitidas por el dispositivo. |
| `npm run android:logs` | Ver logs de React Native y errores nativos del emulador. |
| `adb -s SERIAL logcat -s ReactNativeJS AndroidRuntime` | Ver esos logs en un dispositivo específico, incluido el ZTE. |
| `adb -s emulator-5554 logcat -T 1 -s ExpoSpeechService` | Ver eventos nuevos de reconocimiento en el Pixel. |
| `adb -s emulator-5554 emu avd hostmicon` | Habilitar la entrada del micrófono de Windows en el Pixel abierto. |
| `adb -s emulator-5554 emu kill` | Cerrar el emulador. |

## Empaquetar e instalar

```powershell
npx expo prebuild --platform android
Push-Location android
try {
  .\gradlew.bat :app:assembleRelease '-PreactNativeArchitectures=arm64-v8a'
} finally {
  Pop-Location
}
```

Usá `arm64-v8a` para el ZTE y `x86_64` para el Pixel_9. Cuando termine la compilación, instalá el APK en el dispositivo elegido.

```powershell
adb -s SERIAL install -r .\android\app\build\outputs\apk\release\app-release.apk
Get-Item .\android\app\build\outputs\apk\release\app-release.apk | Select-Object Name, Length, LastWriteTime
```

**Lyric Voice Sync** abre sin Metro. **Lyric Voice Sync Dev** usa Metro y tiene su propio repertorio.
