global_conf = configuration_data()
global_conf.set_quoted('APP_ID', application_id)
global_conf.set_quoted('PKGDATADIR', pkgdatadir)
global_conf.set_quoted('PROFILE', profile)
global_conf.set_quoted('VERSION', version + version_suffix)
global_conf.set_quoted('GETTEXT_PACKAGE', gettext_package)
global_conf.set_quoted('LOCALEDIR', localedir)
configure_file(
  input: 'config.rs.in',
  output: 'config.rs',
  configuration: global_conf
)
# Copy the config.rs output to the source directory.
run_command(
  'cp',
  meson.project_build_root() / 'src' / 'config.rs',
  meson.project_source_root() / 'src' / 'config.rs',
  check: true
)

cargo_options = [ '--manifest-path', meson.project_source_root() / 'Cargo.toml' ]
cargo_options += [ '--target-dir', meson.project_build_root() / 'src' ]

if get_option('profile') == 'default'
  cargo_options += [ '--release' ]
  rust_target = 'release'
  message('Building in release mode')
else
  rust_target = 'debug'
  message('Building in debug mode')
endif

cargo_env = [ 'CARGO_HOME=' + meson.project_build_root() / 'cargo-home' ]

custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  output: meson.project_name(),
  console: true,
  install: true,
  install_dir: bindir,
  depends: resources,
  command: [
    'env',
    cargo_env,
    cargo, 'build',
    cargo_options,
    '&&',
    'cp', 'src' / rust_target / meson.project_name(), '@OUTPUT@',
  ]
)

test(
  'cargo-test',
  cargo,
  args: [
    'test',
    cargo_options,
    '--',
    '--nocapture',
  ],
  env: [
    'RUST_BACKTRACE=1',
    cargo_env
  ],
  timeout: 300, # give cargo more time
)

# src/config.rs is generated above, before any test runs. `mod config` carries
# `#[rustfmt::skip]` in src/main.rs, so the generated file is not checked.
test(
  'cargo-fmt',
  cargo,
  args: [
    'fmt',
    '--manifest-path', meson.project_source_root() / 'Cargo.toml',
    '--check'
  ],
  env: [
    cargo_env
  ],
  timeout: 60,
)

test(
  'cargo-clippy',
  cargo,
  args: [
    'clippy',
    cargo_options,
    '--',
    '-D',
    'warnings'
  ],
  env: [
    cargo_env
  ],
  timeout: 300, # give cargo more time
)

# `cargo-clippy` above does not compile test code, and test code is where a
# fixed name under the shared temp dir has turned up before. Check every target
# for the `disallowed-methods` in clippy.toml only: test code has other clippy
# warnings, and those must not fail this.
test(
  'cargo-clippy-temp-dir',
  cargo,
  args: [
    'clippy',
    cargo_options,
    '--all-targets',
    '--',
    '-A',
    'clippy::all',
    '-D',
    'clippy::disallowed_methods'
  ],
  env: [
    cargo_env
  ],
  timeout: 300, # give cargo more time
)
