# -*- mode: ruby -*-
# vi: set ft=ruby :

require 'concurrent'

Vagrant.configure("2") do |config|
  config.vm.box = "drehplattform-treiber-fw-devvm"
  config.vm.box_url = "file://#{File.expand_path('vagrant-box/drehplattform-treiber-fw-devvm.box', __dir__)}"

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

  config.vm.provision "shell", name: "target-dir-part1", privileged: false, run: "always", inline: <<-SHELL
    mkdir -p /work/drehplattform-treiber-fw/target
  SHELL

  config.vm.provision "shell", name: "target-dir-part2", privileged: true, run: "always", inline: <<-SHELL
    mount -t tmpfs none /work/drehplattform-treiber-fw/target
  SHELL

  # Run this manually with vagrant provision --provision-with disable-internet
  # Note that you probably also want to change .cargo/config.toml as well (see comments in that file)
  config.vm.provision "shell", name: "disable-internet", privileged: true, run: "never", inline: <<-SHELL
    systemctl enable --now nftables.service
  SHELL

  # Run this manually with vagrant provision --provision-with enable-internet
  # Note that you probably also want to change .cargo/config.toml as well (see comments in that file)
  config.vm.provision "shell", name: "enable-internet", privileged: true, run: "never", inline: <<-SHELL
    systemctl disable --now nftables.service
  SHELL

end
