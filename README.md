# drehplattform-treiber-fw

This directory contains the firmware for the rotation stage driver (Drehplattform-Treiber).

## Development environment

The development environment can be installed manually, but for convenience it is also available as a [Vagrant](https://www.vagrantup.com) development machine. Vagrant uses VirtualBox to set up a virtual machine containing all the development tools automatically, based on what is configured in the `Vagrantfile` in this repository.

1. [Install Vagrant](https://developer.hashicorp.com/vagrant/install)
2. [Install VirtualBox](https://www.virtualbox.org/)
3. In a terminal, run:
   ```shell
   vagrant up
   vagrant ssh
   ```
4. You are now inside the development machine. The code is found at `/work/drehplattform-treiber-fw`:
   ```shell
   cd /work/drehplattform-treiber-fw
   ls
   ```
5. While the development VM is running, any ST-LINK/V2-1 devices (programming device for the STM32 series of microcontrollers) are taken away from the host machine and instead connected to the virtual machine.
   While the programming USB port of the driver is connected to your computer, running
   ```shell
   probe-rs list
   ```
   should show:
   ```none
   The following debug probes were found:
   [0]: STLink V2-1 -- 0483:374b:066FFF484971754867125620 (ST-LINK)
   ```

You can also develop without a VM. In that case, look inside the `Vagrantfile` and follow the steps automated there manually.

## Connecting to the dev VM with VS Code

You can connect to the development VM with Visual Studio Code, which is the recommended setup. To do so, follow these steps:

1. Run `.\scripts\devvm-ssh-setup.ps1`, or alternatively, add the output of `vagrant ssh-config --host drehplattform-treiber-fw-devvm` to your `~/.ssh/config` file manually.
2. Install the [Remote-SSH](https://code.visualstudio.com/docs/remote/ssh) extension for VS Code.
3. Make sure the development VM is running: `vagrant up`
4. Either:
   1. Connect manually:
      1. Click the remote connect button (blue button in the bottom left of VS Code), select "Connect to Host..." and pick `drehplattform-treiber-fw-devvm` from the list. Select "Linux" if prompted.
      2. Open the `/work/drehplattform-treiber-fw` directory.
   2. or double-click the `drehplattform-treiber-fw-devvm.code-workspace` file in Windows Explorer, or in VS Code, select File -> Open Workspace from File... -> `drehplattform-treiber-fw-devvm.code-workspace`.
5. When prompted, install the recommended VS code extensions for this workspace. If you are not getting the popup message or missed it, select Help -> Show All Commands -> search for "Extensions: Show Recommended Extensions". Then install all that are shown.
6. After you are done, the development VM can be stopped using `vagrant halt`.

## Running, building, debugging

To check if the project would compile:
```shell
cargo check
```

To actually build the whole project (takes longer than a check):
```shell
cargo build
```

To flash the firmware to the device and then see the log output:
```shell
cargo run
```

To just flash without seeing log output later, use:
```shell
cargo flash --chip STM32F303RE
```

To build, upload the firmare and then debug, open the "Run and Debug" tab in VS Code and run the pre-configured "drehplattform-treiber-fw debug" configuration. Note: The debugger will halt the execution right after reset. This allows you to set breakpoints which will be hit reliably. (Without this, the code begins running immediately, before all breakpoints are fully set up.)

## Credits

This repository is based on [knurling-rs/app-template](https://github.com/knurling-rs/app-template).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  http://www.apache.org/licenses/LICENSE-2.0)

- MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

## Running tests

> NOTE: This section of the README is (for now) unchanged from the template that this repository is based on. This will be updated once the first unit tests/integration tests are in place.

The template comes configured for running unit tests and integration tests on the target.

Unit tests reside in the library crate and can test private API; the initial set of unit tests are in `src/lib.rs`.
`cargo test --lib` will run those unit tests.

```console
$ cargo test --lib
(1/1) running `it_works`...
└─ app::unit_tests::__defmt_test_entry @ src/lib.rs:33
all tests passed!
└─ app::unit_tests::__defmt_test_entry @ src/lib.rs:28
```

Integration tests reside in the `tests` directory; the initial set of integration tests are in `tests/integration.rs`.
`cargo test --test integration` will run those integration tests.
Note that the argument of the `--test` flag must match the name of the test file in the `tests` directory.

```console
$ cargo test --test integration
(1/1) running `it_works`...
└─ integration::tests::__defmt_test_entry @ tests/integration.rs:13
all tests passed!
└─ integration::tests::__defmt_test_entry @ tests/integration.rs:8
```

Note that to add a new test file to the `tests` directory you also need to add a new `[[test]]` section to `Cargo.toml`.
