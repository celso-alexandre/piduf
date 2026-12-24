# Only for a computer without Fedora's Qt and compiler: ./dev normally borrows the host's /usr, read-only, and downloads nothing.
# Build (network: registry.fedoraproject.org, cdn.registry.fedoraproject.org, mirrors.fedoraproject.org and the mirrors it
# names, static.rust-lang.org; all 443/tcp):  podman build -t localhost/piduf-dev:1 -f Containerfile .
# Pin the digest after the first pull:  podman image inspect --format '{{.Digest}}' registry.fedoraproject.org/fedora:45
FROM registry.fedoraproject.org/fedora:45
RUN dnf install -y --setopt=install_weak_deps=False gcc-c++ git-core python3 rustup cargo-deny \
      qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qtsvg qt6-qtwayland cups-devel cups-filters cups-ipptool cairo-devel glib2-devel poppler-glib qpdf-libs \
      google-noto-sans-fonts \
 && dnf clean all
RUN rustup-init -y --profile minimal --default-toolchain 1.99.1
