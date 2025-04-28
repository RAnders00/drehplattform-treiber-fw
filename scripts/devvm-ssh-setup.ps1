$ErrorActionPreference = 'Stop'

# Parameters
$vmName = "drehplattform-treiber-fw-devvm"  # <-- Change this as needed

# Set paths
$sshDir = Join-Path $HOME ".ssh"
$configFile = Join-Path $sshDir "config"
$configDDir = Join-Path $sshDir "config.d"
$vmConfigFile = Join-Path $configDDir $vmName
$includeLine = "Include config.d/*"

# Ensure ~/.ssh directory exists with correct permissions
if (-Not (Test-Path $sshDir)) {
    New-Item -ItemType Directory -Path $sshDir | Out-Null
    icacls $sshDir /inheritance:r /grant:r "$($env:USERNAME):(R,W)" /T | Out-Null
}

# Ensure ~/.ssh/config file exists with correct permissions
if (-Not (Test-Path $configFile)) {
    New-Item -ItemType File -Path $configFile | Out-Null
    icacls $configFile /inheritance:r /grant:r "$($env:USERNAME):(R,W)" | Out-Null
}

# Ensure ~/.ssh/config.d directory exists with correct permissions
if (-Not (Test-Path $configDDir)) {
    New-Item -ItemType Directory -Path $configDDir | Out-Null
    icacls $configDDir /inheritance:r /grant:r "$($env:USERNAME):(R,W)" /T | Out-Null
}

# Run the Vagrant command
$vagrantOutput = & vagrant ssh-config --host $vmName 2>&1
if ($LASTEXITCODE -eq 0) {
    # Check if the Include line exists in the main config
    $configLines = Get-Content -Path $configFile -ErrorAction Stop
    if (-not ($configLines -match [regex]::Escape($includeLine))) {
        # Add the Include line to the start of the file
        "$includeLine`n`n" + (Get-Content $configFile -Raw) | Set-Content $configFile -Encoding utf8 -NoNewline
        Write-Output "Include line added to the start of $configFile."
    } else {
        Write-Output "Include line already present. No changes to $configFile."
    }

    # Overwrite the VM-specific config file
    $vagrantOutput | Out-File -FilePath $vmConfigFile -Encoding utf8
    icacls $vmConfigFile /inheritance:r /grant:r "$($env:USERNAME):(R,W)" | Out-Null
    Write-Output "VM-specific SSH config written to $vmConfigFile."
} else {
    Write-Output "Running ``vagrant ssh-config --host $vmName`` failed:"
    Write-Output $vagrantOutput
}

Write-Output "`nSSH setup completed. Log in with ``ssh $vmName``."
