param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
. (Join-Path $PSScriptRoot '../lib/Locales.ps1')

# Validate every input before creating or overwriting generated outputs.
$locale = Get-LocaleCatalog -Root $projectRoot
$catalogs = $locale.Catalogs
$baseline = $locale.Keys

$productVersion = Get-ProductVersion
$version = [semver]$productVersion
$flags = if ($version.PreReleaseLabel) { '0x2L' } else { '0x0L' }

foreach ($language in $catalogs.Keys) {
    $strings = $catalogs[$language]
    $dir = Join-Path $projectRoot "ui\Strings\$language"
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $settings = [Xml.XmlWriterSettings]::new()
    $settings.Indent = $true
    $settings.Encoding = [Text.UTF8Encoding]::new($false)
    $writer = [Xml.XmlWriter]::Create((Join-Path $dir 'Resources.resw'), $settings)
    try {
        $writer.WriteStartDocument()
        $writer.WriteStartElement('root')
        foreach ($header in ([ordered]@{resmimetype='text/microsoft-resx';version='2.0';reader='System.Resources.ResXResourceReader, System.Windows.Forms';writer='System.Resources.ResXResourceWriter, System.Windows.Forms'}).GetEnumerator()) {
            $writer.WriteStartElement('resheader')
            $writer.WriteAttributeString('name', $header.Key)
            $writer.WriteElementString('value', $header.Value)
            $writer.WriteEndElement()
        }
        foreach ($key in $baseline) {
            $writer.WriteStartElement('data')
            $writer.WriteAttributeString('name', $key)
            $writer.WriteAttributeString('xml', 'space', $null, 'preserve')
            $writer.WriteElementString('value', $strings[$key])
            $writer.WriteEndElement()
        }
        $writer.WriteEndElement()
        $writer.WriteEndDocument()
    } finally { $writer.Dispose() }
}
Write-Output "Generated WinUI resources for $($baseline.Count) shared locale keys."

$generated = Join-Path $projectRoot 'ui/Generated Files'
New-Item -ItemType Directory -Path $generated -Force | Out-Null
@("#define PD_FILE_VERSION $($version.Major),$($version.Minor),$($version.Patch),0", ('#define PD_VERSION_STRING "' + $productVersion + '\0"'), "#define PD_FILE_FLAGS $flags") | Set-Content -LiteralPath (Join-Path $generated 'ProductVersion.g.h') -Encoding ascii
