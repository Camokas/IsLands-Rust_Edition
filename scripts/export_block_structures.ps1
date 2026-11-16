# Builds data/block_structures.json from the exported BlockStructuresDatabase asset (parameters)
# and the block templates printed by ClaudeFloraDump (BS / BB lines, in database order).
$db = Get-Content 'S:\UNITY\Projects\_OldProjects\RustPort\export\assets\Prefabs_World_BlockStructures_BlockStructuresDatabase.asset.json' -Raw | ConvertFrom-Json
$static = Get-Content "$env:TEMP\flora_dump3\flora_static.txt"
$templates = @{}
$cur = $null
foreach ($l in $static) {
    if ($l -match '^BS (\S+) (\d+) (-?\d+) (-?\d+) (-?\d+) (-?\d+) (-?\d+) (-?\d+)$') {
        $cur = $matches[1]
        $templates[$cur] = @{ n = [int]$matches[2]; min = @([int]$matches[3], [int]$matches[4], [int]$matches[5]); size = @([int]$matches[6], [int]$matches[7], [int]$matches[8]); blocks = New-Object System.Collections.ArrayList }
    } elseif ($l -match '^BB (-?\d+) (-?\d+) (-?\d+) (\d+)$' -and $cur) {
        [void]$templates[$cur].blocks.Add(@([int]$matches[1], [int]$matches[2], [int]$matches[3], [int]$matches[4]))
    }
}
$out = New-Object System.Collections.ArrayList
foreach ($p in $db.data.prototypes) {
    $t = $templates[$p.id]
    if ($null -eq $t) { throw "no template for $($p.id)" }
    if ($t.n -ne $t.blocks.Count) { throw "block count mismatch for $($p.id): $($t.n) vs $($t.blocks.Count)" }
    $blocks = ($t.blocks | ForEach-Object { '[' + ($_ -join ',') + ']' }) -join ','
    $biomes = ($p.allowedBiomes | ForEach-Object { [string]$_ }) -join ','
    $o = '{"id":"' + $p.id + '","allowed_biomes":[' + $biomes + '],"seed_offset":' + $p.noise.seedOffset + ',"frequency":' + ([string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:R}', [single]$p.noise.frequency)) + ',"threshold":' + ([string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:R}', [single]$p.noise.threshold)) + ',"spawn_chance":' + ([string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:R}', [single]$p.spawnChance)) + ',"grid_step":' + $p.gridStep + ',"max_per_chunk":' + $p.maxPerChunk + ',"y_offset_min":' + $p.yOffsetMin + ',"y_offset_max":' + $p.yOffsetMax + ',"rotation_mask":' + $p.allowedRotations + ',"require_inside_chunk":' + ([string]$p.requireInsideChunk).ToLower() + ',"replace_only_air":' + ([string]$p.replaceOnlyAir).ToLower() + ',"bounds_min":[' + ($t.min -join ',') + '],"bounds_size":[' + ($t.size -join ',') + '],"blocks":[' + $blocks + ']}'
    [void]$out.Add($o)
}
$json = '{"protos":[' + ($out -join ",`n") + ']}'
[IO.File]::WriteAllText('S:\UNITY\Projects\_OldProjects\RustPort\data\block_structures.json', $json, (New-Object Text.UTF8Encoding $false))
"exported $($out.Count) block structure prototypes"
