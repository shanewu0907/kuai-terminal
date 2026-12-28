%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none

Name:           kuai
Version:        %{kuai_version}
Release:        1
Summary:        Animated Kuai Kuai for the terminal
License:        GPL-3.0-or-later
URL:            https://github.com/shanewu0907/kuai-terminal
Source0:        kuai
Source1:        LICENSE
ExclusiveArch:  x86_64 aarch64

%description
Play the rotating Kuai Kuai animation in a terminal.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_bindir}/kuai
install -Dm644 %{SOURCE1} %{buildroot}%{_licensedir}/%{name}/LICENSE

%files
%{_bindir}/kuai
%license %{_licensedir}/%{name}/LICENSE
