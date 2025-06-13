# -*- mode: ruby -*-
# vi: set ft=ruby :

require 'concurrent'

# All Vagrant configuration is done below. The "2" in Vagrant.configure
# configures the configuration version (we support older styles for
# backwards compatibility). Please don't change it unless you know what
# you're doing.
Vagrant.configure("2") do |config|
  # The most common configuration options are documented and commented below.
  # For a complete reference, please see the online documentation at
  # https://docs.vagrantup.com.

  # Every Vagrant development environment requires a box. You can search for
  # boxes at https://vagrantcloud.com/search.
  config.vm.box = "generic/debian12"

  # Disable automatic box update checking. If you disable this, then
  # boxes will only be checked for updates when the user runs
  # `vagrant box outdated`. This is not recommended.
  # config.vm.box_check_update = false

  # Create a forwarded port mapping which allows access to a specific port
  # within the machine from a port on the host machine. In the example below,
  # accessing "localhost:8080" will access port 80 on the guest machine.
  # NOTE: This will enable public access to the opened port
  # config.vm.network "forwarded_port", guest: 80, host: 8080

  # Create a forwarded port mapping which allows access to a specific port
  # within the machine from a port on the host machine and only allow access
  # via 127.0.0.1 to disable public access
  # config.vm.network "forwarded_port", guest: 80, host: 8080, host_ip: "127.0.0.1"

  # Create a private network, which allows host-only access to the machine
  # using a specific IP.
  # config.vm.network "private_network", ip: "192.168.33.10"

  # Create a public network, which generally matched to bridged network.
  # Bridged networks make the machine appear as another physical device on
  # your network.
  # config.vm.network "public_network"

  # Share an additional folder to the guest VM. The first argument is
  # the path on the host to the actual folder. The second argument is
  # the path on the guest to mount the folder. And the optional third
  # argument is a set of non-required options.
  config.vm.synced_folder ".", "/work/drehplattform-treiber-fw"

  # Disable the default share of the current code directory. Doing this
  # provides improved isolation between the vagrant box and your host
  # by making sure your Vagrantfile isn't accessible to the vagrant box.
  # If you use this you may want to enable additional shared subfolders as
  # shown above.
  config.vm.synced_folder ".", "/vagrant", disabled: true

  # Provider-specific configuration so you can fine-tune various
  # backing providers for Vagrant. These expose provider-specific options.
  # Example for VirtualBox:
  #
  config.vm.provider "virtualbox" do |vb|
    # Display the VirtualBox GUI when booting the machine
    #vb.gui = true
  
    # Customize the amount of memory on the VM:
    vb.memory = "8192"

    vb.cpus = Concurrent.physical_processor_count
  
    # Enable USB Controller on VirtualBox
    vb.customize ["modifyvm", :id, "--usb-xhci", "on"]

    # Connect any ST-LINK/V2-1 USB devices to the VM
    # https://www.virtualbox.org/manual/ch08.html#vboxmanage-usbfilter
    vb.customize ["usbfilter", "add", "0",
      "--target", :id,
      "--name", "STMicroelectronics STM32 ST-LINK/V2-1",
      "--vendorid", "0483",
      "--productid", "374B"]
  end


  # View the documentation for the provider you are using for more
  # information on available options.

  # Enable provisioning with a shell script. Additional provisioners such as
  # Ansible, Chef, Docker, Puppet and Salt are also available. Please see the
  # documentation for more information about their specific syntax and use.
  config.vm.provision "shell", inline: <<-SHELL
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get dist-upgrade -y
    # usbutils for lsusb
    DEBIAN_FRONTEND=noninteractive apt-get install -y git curl usbutils clang-14 arm-none-eabi-gcc
    DEBIAN_FRONTEND=noninteractive apt-get autoremove -y
    apt-get clean -y

    wget -q https://probe.rs/files/69-probe-rs.rules -O /etc/udev/rules.d/69-probe-rs.rules
    udevadm control --reload
    udevadm trigger
    usermod -aG plugdev $USER
  SHELL

  config.vm.provision "shell", privileged: false, inline: <<-SHELL
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    . "$HOME/.cargo/env"
    rustup target add thumbv7em-none-eabihf
    cargo install cargo-binutils
    rustup component add llvm-tools

    cargo install flip-link --version 0.1.10
    curl --proto '=https' --tlsv1.2 -LsSf https://github.com/probe-rs/probe-rs/releases/download/v0.27.0/probe-rs-tools-installer.sh | sh
  SHELL

  config.vm.provision "shell", name: "target-dir-part1", privileged: false, run: "always", inline: <<-SHELL
    mkdir -p /work/drehplattform-treiber-fw/target
  SHELL

  config.vm.provision "shell", name: "target-dir-part2", privileged: true, run: "always", inline: <<-SHELL
    mount -t tmpfs none /work/drehplattform-treiber-fw/target
  SHELL

  config.vm.provision "shell", name: "disable-internet", privileged: true, inline: <<-SHELL
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get install -y nftables
    # Write nftables config
    cat <<'EOF' > /etc/nftables.conf
#!/usr/sbin/nft -f

flush ruleset

table inet filter {
    chain input {
        type filter hook input priority 0; policy drop;

        # Allow loopback
        iif lo accept

        # Allow established and related connections
        ct state established,related accept

        # Allow incoming SSH
        tcp dport 22 ct state new accept
    }

    chain forward {
        type filter hook forward priority 0; policy drop;
    }

    chain output {
        type filter hook output priority 0; policy drop;

        # Allow loopback
        oif lo accept

        # Allow established and related connections
        ct state established,related accept
    }
}
EOF

    # Enable and start nftables
    systemctl enable nftables
    systemctl restart nftables
  SHELL
end
