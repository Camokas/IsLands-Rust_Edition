$hash = @{}
foreach ($l in (Get-Content "$env:TEMP\flora_dump\flora_static.txt" | Where-Object { $_ -like 'P *' })) {
    if ($l -match '^P (\d+) ([0-9a-f]{8}) (.*)$') {
        $hash[$matches[3].Trim()] = [Convert]::ToInt32($matches[2], 16)
    }
}
$src = 'S:\UNITY\Projects\_OldProjects\RustWork\flora\data\flora_protos.json'
$txt = [IO.File]::ReadAllText($src)
$script:cnt = 0
$evaluator = {
    param($m)
    $k = $m.Groups[1].Value.Trim()
    if ($hash.ContainsKey($k)) {
        $script:cnt++
        return $m.Value + "`n" + '"code_hash": ' + $hash[$k] + ','
    }
    return $m.Value
}
$out = [regex]::Replace($txt, '"id":\s*"([^"]*)",', $evaluator)
[IO.File]::WriteAllText('S:\UNITY\Projects\_OldProjects\RustPort\data\flora_protos.json', $out, (New-Object Text.UTF8Encoding $false))
"inserted: $($script:cnt)"
