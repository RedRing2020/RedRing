<#
.SYNOPSIS
    試験に足した行の、許容誤差の数値の直書きの検出
.DESCRIPTION
    運用ルール「試験の値は analysis::test_constants を既定の参照元とし、通常の場合に数値をそのまま書かない。
    個別に調整が要るときは、試験の中に意味の分かる名前の定数を置く」
    （dev/architecture/GEOMETRIC_TOLERANCE_USAGE_RULES.md「運用ルール」）の違反を検出して失敗します。

    今ある試験には数値の直書きが多く残っているため、develop から分かれた後に足した行（まだコミットしていない
    変更を含む）と、まだ追跡していないファイルの行だけを調べます。

    対象:
    - 試験のファイル（tests.rs・*_tests.rs・test_fixtures.rs・tests/ の下）の *.rs
    - 指数で書いた数値（1e-9・1.0e-12 など。許容誤差の値はほぼこの形で書く）

    検出しないもの:
    - 定数の定義の行（const NAME: f64 = 1.0e-9;。複数行にわたる定義は、const の行から、行末が ; の行まで。
      既にある定義の途中に足した行も含む）
    - コメントだけの行
    - 行末に「test-literal-check: allow」を付けた行（数値のまま書く理由を、同じ行か前の行のコメントに書く）
.EXAMPLE
    pwsh scripts/check_test_literals.ps1
#>

$ErrorActionPreference = "Stop"
# git の出力（日本語などを含むパス）を UTF-8 として受け取る
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    $base = git merge-base HEAD origin/develop 2>$null
    if ($LASTEXITCODE -ne 0 -or -not $base) {
        Write-Host "origin/develop が見つからないため、試験の数値の直書きの検査を飛ばします（git fetch origin develop で取れます）" -ForegroundColor Yellow
        exit 0
    }

    $testFileRegex = '(^|/)(tests\.rs|[^/]+_tests\.rs|test_fixtures\.rs)$|(^|/)tests/'
    $literalRegex = '(?<![A-Za-z0-9_.])\d[\d_]*(\.[\d_]+)?[eE]-\d+'
    $constRegex = '^\s*(pub(\([a-z]+\))?\s+)?const\s+[A-Z0-9_]+\s*:'
    $commentRegex = '^\s*//'
    $allowMarkerRegex = 'test-literal-check: allow\s*$'
    # 文の終わり（行末の ;。[f64; 2] のような型の中の ; と区別する）
    $statementEndRegex = ';\s*(//.*)?$'

    # 試験のファイルごとの、調べる行の番号（作業ツリーのファイルの行番号）。$null はすべての行
    $addedLines = [ordered]@{}

    # 分かれた所から作業ツリーまでの差分（まだコミットしていない変更を含む）。足した行の番号だけを取る。
    # 近いまとまりの間の行を出さない（--inter-hunk-context=0。Git の設定で出すと、行番号がずれる）。変換しない元のコードを
    # 調べ（--no-textconv）、属性でバイナリ扱いにされても足した行を出す（--text）。
    # パスの頭を a/・b/ に固める（--src-prefix・--dst-prefix。Git の設定で w/ などになると、読むファイルを取り違える）。
    # 日本語などを含むパスを、エスケープせずに出す（core.quotepath=false）
    $diff = git -c core.quotepath=false diff --no-color --no-ext-diff --no-textconv --text --src-prefix=a/ --dst-prefix=b/ --unified=0 --inter-hunk-context=0 $base -- "*.rs"
    if ($LASTEXITCODE -ne 0) {
        throw "git diff failed"
    }

    $path = $null
    $lineNumber = 0
    # ファイルの見出し（diff --git から最初の @@ まで）の中か。まとまりの中の「+++ 」で始まる行（試験のコードの
    # 「++ 」で始まる行を足したもの）を、ファイルの境目と取り違えない
    $inFileHeader = $false
    foreach ($line in $diff) {
        if ($line.StartsWith("diff --git ")) {
            $inFileHeader = $true
            $path = $null
            continue
        }
        if ($inFileHeader -and $line -match '^\+\+\+ (.*)$') {
            # 空白を含むパスは後ろにタブが付き、引用符や \ を含むパスは、引用符で囲まれてエスケープされる
            $header = $Matches[1].TrimEnd("`t")
            if ($header -match '^"(.*)"$') {
                $header = $Matches[1] -replace '\\(["\\])', '$1'
            }
            $path = $header -replace '^b/', ''
            if ($path -notmatch $testFileRegex) {
                $path = $null
            }
            continue
        }
        if ($line -match '^@@ -\d+(,\d+)? \+(\d+)(,\d+)? @@') {
            $inFileHeader = $false
            $lineNumber = [int]$Matches[2]
            continue
        }
        if (-not $inFileHeader -and $path -and $line.StartsWith("+")) {
            if (-not $addedLines.Contains($path)) {
                $addedLines[$path] = [System.Collections.Generic.HashSet[int]]::new()
            }
            [void]$addedLines[$path].Add($lineNumber)
            $lineNumber++
        }
    }

    # まだ追跡していないファイルは差分に出ないため、すべての行を足した行として調べる
    $untracked = git ls-files --others --exclude-standard -z -- "*.rs"
    if ($LASTEXITCODE -ne 0) {
        throw "git ls-files failed"
    }
    foreach ($path in ($untracked -split "`0" | Where-Object { $_ })) {
        if ($path -match $testFileRegex) {
            $addedLines[$path] = $null
        }
    }

    # ファイルを先頭から読み、各行が複数行の定数の定義の中かを追いながら、調べる行だけを調べる。
    # 既にある定義の途中に足した行も、定義の中と分かる
    $violations = [System.Collections.Generic.List[object]]::new()
    foreach ($path in $addedLines.Keys) {
        $targets = $addedLines[$path]
        $lineNumber = 0
        $inConst = $false
        foreach ($text in (Get-Content -LiteralPath $path -Encoding utf8)) {
            $lineNumber++
            $inConstBefore = $inConst
            # コメントだけの行は、行末の ; でも定義の終わりとみなさない
            if (($inConstBefore -and $text -notmatch $commentRegex) -or $text -match $constRegex) {
                $inConst = $text -notmatch $statementEndRegex
            }
            if ($null -ne $targets -and -not $targets.Contains($lineNumber)) {
                continue
            }
            $ignored = $inConstBefore -or ($text -match $constRegex) -or ($text -match $commentRegex) -or ($text -match $allowMarkerRegex)
            if (-not $ignored -and $text -match $literalRegex) {
                $violations.Add([PSCustomObject]@{
                        Path = $path
                        Line = $lineNumber
                        Text = $text.Trim()
                    })
            }
        }
    }
}
finally {
    Pop-Location
}

if ($violations.Count -gt 0) {
    Write-Host "試験に足した行に、許容誤差の数値がそのまま書かれています:" -ForegroundColor Red
    foreach ($violation in $violations) {
        Write-Host ("  {0}:{1} {2}" -f $violation.Path, $violation.Line, $violation.Text)
    }
    Write-Host ""
    Write-Host "analysis::test_constants の定数か、試験の中の名前の付いた定数（理由をコメントに書く）を使ってください（GEOMETRIC_TOLERANCE_USAGE_RULES.md「運用ルール」）。" -ForegroundColor Yellow
    Write-Host "数値のまま書く理由があるときは、理由をコメントに書き、行末に「test-literal-check: allow」を付けてください。" -ForegroundColor Yellow
    exit 1
}

Write-Host "✓ 試験に足した行に、許容誤差の数値の直書きなし" -ForegroundColor Green
exit 0
