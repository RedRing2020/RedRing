<#
.SYNOPSIS
    Push前の完全なコード品質チェック
.DESCRIPTION
    次のチェックを順番に実行：
    1. cargo fmt --all -- --check (フォーマットチェック)
    2. cargo clippy --all-targets --all-features --workspace -- -D warnings (リント)
    3. cargo check --release --workspace (release の設定でだけ有効になるコードの確認)
    4. cargo test --workspace (テスト)
    5. scripts/check_message_language_policy.ps1 (ログとエラーの文が英語かのチェック)
    6. scripts/check_github_refs_in_source.ps1 (ソースコード中の GitHub 固有情報チェック)
    7. scripts/check_test_literals.ps1 (試験に足した行の、許容誤差の数値の直書きチェック)
    8. scripts/check_unused_public_api.ps1 (呼び出し元のない公開メソッド・trait定義のメソッド・簡易実装の記載。警告のみ)
    
    1〜7 のチェックが通らないと、このスクリプトは失敗します。8 は警告のみで失敗にしません。
    
.EXAMPLE
    pwsh scripts/check_all_before_push.ps1
#>

$ErrorActionPreference = "Stop"

Write-Host "========================================" -ForegroundColor Cyan
Write-Host "Push前の完全チェック" -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan
Write-Host ""

# 1. フォーマットチェック
Write-Host "[1/8] フォーマットチェック..." -ForegroundColor Yellow
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ フォーマッティングエラーを検出" -ForegroundColor Red
    Write-Host "実行: cargo fmt --all" -ForegroundColor Yellow
    exit 1
}
Write-Host "✓ フォーマットOK" -ForegroundColor Green
Write-Host ""

# 2. Clippy チェック
Write-Host "[2/8] Clippy リントチェック..." -ForegroundColor Yellow
cargo clippy --all-targets --all-features --workspace -- -D warnings
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ Clippy警告を検出" -ForegroundColor Red
    exit 1
}
Write-Host "✓ Clippy OK" -ForegroundColor Green
Write-Host ""

# 3. release の設定でのビルドの確認（debug_assertions が無効のときだけ有効になるコード）
Write-Host "[3/8] release の設定でのビルドの確認..." -ForegroundColor Yellow
cargo check --release --workspace
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ release の設定でのビルドに失敗" -ForegroundColor Red
    exit 1
}
Write-Host "✓ release の設定でのビルド OK" -ForegroundColor Green
Write-Host ""

# 4. テスト実行
Write-Host "[4/8] テスト実行..." -ForegroundColor Yellow
cargo test --workspace
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ テスト失敗" -ForegroundColor Red
    exit 1
}
Write-Host "✓ テスト OK" -ForegroundColor Green
Write-Host ""

# 5. 実行時文言の言語ポリシーチェック
Write-Host "[5/8] 実行時文言の言語ポリシーチェック..." -ForegroundColor Yellow
$messagePolicyScript = Join-Path $PSScriptRoot "check_message_language_policy.ps1"
pwsh -NoProfile -ExecutionPolicy Bypass -File $messagePolicyScript
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ 実行時文言の言語ポリシー違反を検出" -ForegroundColor Red
    exit 1
}
Write-Host "✓ 言語ポリシー OK" -ForegroundColor Green
Write-Host ""

# 6. ソースコード中の GitHub 固有情報チェック
Write-Host "[6/8] ソースコード中の GitHub 固有情報チェック..." -ForegroundColor Yellow
$githubRefsScript = Join-Path $PSScriptRoot "check_github_refs_in_source.ps1"
pwsh -NoProfile -ExecutionPolicy Bypass -File $githubRefsScript
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ ソースコード中の GitHub 固有情報を検出" -ForegroundColor Red
    exit 1
}
Write-Host ""

# 7. 試験に足した行の、許容誤差の数値の直書きチェック
Write-Host "[7/8] 試験に足した行の、許容誤差の数値の直書きチェック..." -ForegroundColor Yellow
$testLiteralsScript = Join-Path $PSScriptRoot "check_test_literals.ps1"
pwsh -NoProfile -ExecutionPolicy Bypass -File $testLiteralsScript
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "✗ 試験の許容誤差の数値の直書きを検出" -ForegroundColor Red
    exit 1
}
Write-Host ""

# 8. 呼び出し元のない公開メソッド・trait定義のメソッド・簡易実装の記載（警告のみ）
Write-Host "[8/8] 呼び出し元のない公開メソッド・trait定義のメソッド・簡易実装の記載チェック（警告のみ）..." -ForegroundColor Yellow
$unusedApiScript = Join-Path $PSScriptRoot "check_unused_public_api.ps1"
pwsh -NoProfile -ExecutionPolicy Bypass -File $unusedApiScript
Write-Host ""

Write-Host "========================================" -ForegroundColor Green
Write-Host "✓ すべてのチェックが通りました" -ForegroundColor Green
Write-Host "========================================" -ForegroundColor Green
Write-Host ""
Write-Host "Push準備完了。" -ForegroundColor Cyan
exit 0
