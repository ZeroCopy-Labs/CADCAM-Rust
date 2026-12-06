#Requires -Version 7.2
# Compatibility entry point for the former separate authorization launcher.
& (Join-Path $PSScriptRoot '..\publisher\publisher.ps1')
