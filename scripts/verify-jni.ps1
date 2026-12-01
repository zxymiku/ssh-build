param([Parameter(Mandatory)][string]$Jdk, [Parameter(Mandatory)][string]$KotlinCache,
    [string]$StdlibVersion = '2.0.21', [string]$AnnotationsVersion = '13.0')

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$java = Join-Path $Jdk 'bin/java.exe'
function Jar([string]$Group, [string]$Artifact, [string]$Version) {
    $jars = Get-ChildItem -Path (Join-Path $KotlinCache "$Group/$Artifact/$Version/*/$Artifact-$Version.jar") -File
    if ($jars.Count -ne 1) { throw "Expected one cached $Artifact $Version jar" }
    $jars[0].FullName
}
Push-Location $root
try {
    cargo build --locked -p ssh-build-android
    if ($LASTEXITCODE) { throw 'Windows JNI reference build failed.' }
    $version = '2.0.21'
    $stdlib = Jar 'org.jetbrains.kotlin' 'kotlin-stdlib' $StdlibVersion
    $annotations = Jar 'org.jetbrains' 'annotations' $AnnotationsVersion
    $jars = @(
        $stdlib, $annotations,
        (Jar 'org.jetbrains.kotlin' 'kotlin-compiler-embeddable' $version),
        (Jar 'org.jetbrains.intellij.deps' 'trove4j' '1.0.20200330'),
        (Jar 'org.jetbrains.kotlinx' 'kotlinx-coroutines-core-jvm' '1.6.4')
    )
    $classes = Join-Path $root 'target/verification/jni-classes'
    & $java -cp ($jars -join ';') 'org.jetbrains.kotlin.cli.jvm.K2JVMCompiler' '-no-stdlib' '-no-reflect' '-jvm-target' '17' `
        '-classpath' "$stdlib;$annotations" '-d' $classes 'android/app/src/main/java/org/sshbuild/client/Native.kt' 'tests/VerifyJni.kt'
    if ($LASTEXITCODE) { throw 'Kotlin JNI reference compilation failed.' }
    & $java "-Djava.library.path=$root/target/debug" -cp "$classes;$stdlib" 'org.sshbuild.client.VerifyJniKt'
    if ($LASTEXITCODE) { throw 'JNI reference test failed.' }
} finally { Pop-Location }
