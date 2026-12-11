# The TUI sandbox's fixture agent on Windows: it works, asks a question and
# waits for an answer, then finishes; answered `n`, it reports an error
# instead and waits, in error, until it is ended. It reports each state
# with OSC 7501, as a real agent's hooks do, so attention arises without a
# real agent.
# Its launch profile's resume rule types `resumed` when it is resumed,
# which it takes as the answer.

$esc = [char]27
function Report([string]$Fields) { [Console]::Write("$esc]7501;$Fields$esc\") }
function B64([string]$Text) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Text)) }

Report "state=working:app=fixture:msg=$(B64 'Reading the fixtures')"
Write-Host 'fixture agent: reading the fixtures...'
Start-Sleep -Seconds 2
Report "state=blocked:kind=question:app=fixture:msg=$(B64 'Continue? Answer y or n')"
$answer = Read-Host 'Continue? [y/n]'
if ($answer -like 'n*') {
    Report "state=error:app=fixture:msg=$(B64 'Stopped: answered n')"
    Write-Host "fixture agent: you answered '$answer'; stopped."
    Read-Host | Out-Null
    exit 1
}
Report "state=working:app=fixture:msg=$(B64 'Finishing')"
Write-Host "fixture agent: you answered '$answer'; finishing..."
Start-Sleep -Seconds 1
Report "state=done:app=fixture:msg=$(B64 'Finished the fixture task')"
Write-Host 'fixture agent: done.'
Start-Sleep -Seconds 1
