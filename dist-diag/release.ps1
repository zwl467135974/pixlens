param()
$ErrorActionPreference = 'Stop'
$token = '3bf2e142eb65e3b249e1bf4154d8c909'
$repo = 'wyler_admin/pixlens'
$tag = 'v1.4.3'
$name = 'PixLens v1.4.3'
# ASCII-safe body (Gitee API encoding); CRLF to keep markdown line breaks
$body = "## In-app auto update`r`n`r`n- Settings panel now shows the current version with a 'Check for updates' button - no more manual downloads from the Gitee page`r`n- Found a new version: release notes shown inline, download in-app with a progress bar, then one click to launch the installer (the app closes itself, installer handles the old process)`r`n- Optional 'check on startup' toggle - OFF by default (PixLens is local-first; networking only happens with your consent)`r`n- No silent updates by design: the installer is always launched with your explicit click (keeps antivirus heuristics happy)`r`n- Tiny HTTP stack (ureq + Windows schannel certificates) on the Rust side - no CORS, no impact on image pipeline performance`r`n`r`nUpgrade path for this release: install v1.4.3 manually this one time, then all future updates can be done in-app."

[Console]::OutputEncoding = [Text.Encoding]::UTF8
$req = [System.Net.HttpWebRequest]::Create("https://gitee.com/api/v5/repos/$repo/releases")
$req.Method = 'POST'
$req.ContentType = 'application/json; charset=utf-8'
$req.Accept = 'application/json'
$payload = @{
    access_token = $token
    tag_name     = $tag
    name         = $name
    body         = $body
    target_commitish = 'main'
    prerelease   = $false
} | ConvertTo-Json
$bytes = [Text.Encoding]::UTF8.GetBytes($payload)
$req.ContentLength = $bytes.Length
$s = $req.GetRequestStream(); $s.Write($bytes, 0, $bytes.Length); $s.Close()
try {
    $resp = $req.GetResponse()
} catch [System.Net.WebException] {
    $r = $_.Exception.Response
    $sr = New-Object IO.StreamReader($r.GetResponseStream())
    Write-Output ("ERR " + [int]$r.StatusCode + " " + $sr.ReadToEnd())
    exit 1
}
$sr = New-Object IO.StreamReader($resp.GetResponseStream())
$text = $sr.ReadToEnd()
$id = ($text | ConvertFrom-Json).id
Write-Output ("CREATED id=" + $id)
$response = $text

# attach installer
$exe = 'D:\work\pixlens\target\release\bundle\nsis\PixLens_1.4.3_x64-setup.exe'
$boundary = '----pixlensboundary' + [DateTime]::Now.Ticks
$uri = "https://gitee.com/api/v5/repos/$repo/releases/$id/attach_files?access_token=$token"
$req2 = [System.Net.HttpWebRequest]::Create($uri)
$req2.Method = 'POST'
$req2.ContentType = "multipart/form-data; boundary=$boundary"
$fs = [IO.File]::OpenRead($exe)
$head = ("--$boundary`r`nContent-Disposition: form-data; name=`"file`"; filename=`"PixLens_1.4.3_x64-setup.exe`"`r`nContent-Type: application/octet-stream`r`n`r`n").Replace('\"','"')
$headBytes = [Text.Encoding]::UTF8.GetBytes($head)
$tailBytes = [Text.Encoding]::UTF8.GetBytes("`r`n--$boundary--`r`n")
$req2.ContentLength = $headBytes.Length + $fs.Length + $tailBytes.Length
$up = $req2.GetRequestStream()
$up.Write($headBytes, 0, $headBytes.Length)
$buf = New-Object byte[] (64 * 1024)
while (($n = $fs.Read($buf, 0, $buf.Length)) -gt 0) { $up.Write($buf, 0, $n) }
$up.Write($tailBytes, 0, $tailBytes.Length)
$up.Close(); $fs.Close()
try { $resp2 = $req2.GetResponse() } catch [System.Net.WebException] {
    $r2 = $_.Exception.Response
    $sr2 = New-Object IO.StreamReader($r2.GetResponseStream())
    Write-Output ("ATTACH_ERR " + [int]$r2.StatusCode + " " + $sr2.ReadToEnd())
    exit 1
}
$sr2 = New-Object IO.StreamReader($resp2.GetResponseStream())
Write-Output ("ATTACHED " + $sr2.ReadToEnd())
