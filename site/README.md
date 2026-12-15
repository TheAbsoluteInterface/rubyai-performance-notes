# Ruby Notes website

No build system or analytics. GitHub Pages deploys `site/` through `.github/workflows/pages.yml`. Font binaries and their OFL licenses are staged from the same `assets/` used by the application. To preview from the repository root:

```bash
mkdir -p site/fonts
cp assets/{Monocraft.ttf,Inter-Regular.ttf,SourceSerif4-Regular.ttf,JetBrainsMonoNL-Regular.ttf,Silkscreen-Regular.ttf,*-OFL.txt} site/fonts/
python3 -m http.server 8080 --bind 127.0.0.1 --directory site
```

Open http://localhost:8080/. The swatches load lossless screenshots of the Rust app using sample notes. The type tester is browser-only, never saves edits, and loads fonts locally. All installer links use the latest GitHub release.
