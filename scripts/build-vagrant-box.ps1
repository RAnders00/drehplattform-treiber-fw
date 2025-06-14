# Enable strict mode and error handling
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Determine the project root (one directory up from the script's location)
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$projectRoot = Resolve-Path "$scriptDir\.."

# Check if Cargo.toml exists in the project root
$cargoTomlPath = Join-Path $projectRoot "Cargo.toml"
if (-Not (Test-Path $cargoTomlPath)) {
    Write-Error "Cargo.toml not found in expected project root: $projectRoot"
    exit 1
}

# Run all Vagrant commands in the project root without changing the outer shell's location
Push-Location $projectRoot
try {
    Write-Host "Running 'vagrant up builder' in: $projectRoot with VAGRANT_VAGRANTFILE=Vagrantfile.builder"
    $env:VAGRANT_VAGRANTFILE = "Vagrantfile.builder"
    vagrant up builder

    Write-Host "Halting VM..."
    vagrant halt builder

    $boxOutput = "vagrant-box/drehplattform-treiber-fw-devvm.box"
    Write-Host "Packaging VM into: $boxOutput"
    vagrant package builder --output $boxOutput

    Write-Host "Destroying temporary builder VM"
    vagrant destroy builder -f

    Write-Host "Vagrant box build complete."

    Write-Host "Attempting to remove existing Vagrant box (if any)..."
    try {
        vagrant box remove drehplattform-treiber-fw-devvm --all
    } catch {
        Write-Host "No existing box to remove or removal failed (ignored)."
    }
}
finally {
    Pop-Location
    Remove-Item Env:VAGRANT_VAGRANTFILE -ErrorAction SilentlyContinue
}
