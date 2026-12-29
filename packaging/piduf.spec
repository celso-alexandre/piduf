# Built by packaging/build-rpm.sh, which passes the version and packs the crates after checking them.
%global debug_package %{nil}
%global _lto_cflags %{nil}
# Qt marks its symbols "Qt_6", never 6.12: rpm cannot see that a program built with 6.12 does not start with 6.11.
%global qt_built %(rpm -q --qf '%%{version}' qt6-qtbase-devel | grep -oE '^6[.][0-9]+' || echo missing)
# It wants SELinux files that a build container does not have, and there is nothing here to link together.
%undefine __brp_linkdupes

Name:           piduf
Version:        %{pkg_version}
Release:        1%{?dist}
Summary:        PDF reader that prints what it shows

License:        GPL-3.0-only AND (MIT OR Apache-2.0)
URL:            https://github.com/celso-alexandre/piduf
Source0:        piduf-%{version}.tar.gz
Source1:        piduf-%{version}-vendor.tar.gz

ExclusiveArch:  x86_64

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc-c++
BuildRequires:  qt6-qtbase-devel
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  cups-devel
BuildRequires:  cairo-devel
BuildRequires:  glib2-devel
BuildRequires:  poppler-glib
BuildRequires:  desktop-file-utils
BuildRequires:  appstream

# rpmbuild finds the linked libraries by itself. These are programs, QML modules, plugins and a library opened by name.
Requires:       bubblewrap
Requires:       python3
Requires:       cups
Requires:       cups-filters
Requires:       cups-ipptool
Requires:       qpdf-libs
Requires:       glib2
Requires:       systemd
Requires:       qt6-qtbase%{?_isa} >= %{qt_built}
Requires:       qt6-qtdeclarative%{?_isa} >= %{qt_built}
Requires:       qt6-qtsvg%{?_isa}
Requires:       hicolor-icon-theme
Requires:       (kdialog or zenity)
Suggests:       sane-backends

%description
Piduf builds the final sheet itself, previews that same file and prints it with
scaling off, after comparing it with the original PDF. It runs in a bubblewrap
sandbox without network or access to the home folder.

%prep
%setup -q -a 1
mkdir -p .cargo
cat > .cargo/config.toml <<'C'
[source.crates-io]
replace-with = "checked"
[source.checked]
directory = "vendor"
C

%build
cargo build --release --locked --offline

%install
install -D -m 0755 target/release/piduf %{buildroot}%{_libexecdir}/piduf/piduf
install -D -m 0755 launcher/piduf %{buildroot}%{_bindir}/piduf
install -D -m 0644 packaging/piduf.desktop %{buildroot}%{_datadir}/applications/piduf.desktop
install -D -m 0644 icons/piduf.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/piduf.svg
install -D -m 0644 packaging/io.github.celso_alexandre.piduf.metainfo.xml %{buildroot}%{_metainfodir}/io.github.celso_alexandre.piduf.metainfo.xml

%check
sh scripts/private.sh %{buildroot}%{_libexecdir}/piduf/piduf
desktop-file-validate %{buildroot}%{_datadir}/applications/piduf.desktop
appstreamcli validate --no-net %{buildroot}%{_metainfodir}/*.metainfo.xml

%files
%license LICENSE
%doc README.md
%{_bindir}/piduf
%{_libexecdir}/piduf/
%{_datadir}/applications/piduf.desktop
%{_datadir}/icons/hicolor/scalable/apps/piduf.svg
%{_metainfodir}/io.github.celso_alexandre.piduf.metainfo.xml

%changelog
* Tue Dec 29 2026 celso-alexandre - 0.1.2-1
- A job sent while the printer is busy waits in the queue instead of being refused

* Thu Dec 24 2026 celso-alexandre - 0.1.1-1
- Ask for the Qt it was built with: 0.1.0 installed on Qt 6.11 and did not start

* Wed Dec 23 2026 celso-alexandre - 0.1.0-1
- First package
