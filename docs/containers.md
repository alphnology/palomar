# Containers and distribution

For published images and Homebrew installation, see [Release distribution](distribution.md).
The commands below build the container from a source checkout.

```sh
docker build -t palomar:local .
docker run --rm -p 127.0.0.1:4590:4590 palomar:local
sh scripts/container-smoke.sh palomar:local
```

The multi-stage build embeds the UI and runs as UID/GID 65532 in a distroless image.
Only the container listens on all interfaces; publish on loopback for local use.
Use `/_palomar/health` for orchestrator probes; it answers on any Host. Other
routes accept loopback names or `PALOMAR_PUBLIC_URL`, so set it when other containers
call Palomar by service name (for example `PALOMAR_PUBLIC_URL=http://palomar:4590`). To persist container state, mount a
directory writable by UID 65532 and pass `--persist /your-mount/state.json`.
Container CI builds and verifies health, embedded assets, and authenticated Graph reads.
The manual **Distribution artifacts** workflow builds validated embedded binaries for
Linux, macOS, and Windows and uploads workflow artifacts; it does not publish releases.
