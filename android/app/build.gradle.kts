plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

@CacheableTask
abstract class GenerateDesignColors : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val design: RegularFileProperty

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun generate() {
        val source = design.get().asFile.readText().replace("\r\n", "\n")
        val section = source.substringAfter("\ncolors:\n", "")
        val lines = section.lineSequence().takeWhile { it.startsWith("  ") }
        val entries = lines.map { line ->
            val (name, value) = line.trim().split(": ", limit = 2)
            val color = value.trim('"')
            require(color.matches(Regex("#[0-9a-fA-F]{6}")))
            "    <color name=\"${name.replace('-', '_')}\">$color</color>"
        }.joinToString("\n")
        require(entries.isNotEmpty()) { "DESIGN.md must contain color tokens" }
        val output = outputDirectory.get().file("values/design_colors.xml").asFile
        output.parentFile.mkdirs()
        output.writeText("<resources>\n$entries\n</resources>\n")
    }
}

val generateDesignColors = tasks.register<GenerateDesignColors>("generateDesignColors") {
    design.set(rootDir.parentFile.resolve("DESIGN.md"))
}

android {
    namespace = "org.sshbuild.client"
    compileSdk = 35
    buildToolsVersion = "35.0.0"
    ndkVersion = "28.0.13004108"
    defaultConfig {
        applicationId = "org.sshbuild.client"
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        ndk.abiFilters += listOf("arm64-v8a", "x86_64")
    }
    sourceSets["main"].jniLibs.srcDir(rootDir.resolve("build/native"))
    sourceSets["main"].assets.srcDir(rootDir.resolve("build/assets"))
    packaging { jniLibs { useLegacyPackaging = false } }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

androidComponents {
    onVariants { variant ->
        variant.sources.res?.addGeneratedSourceDirectory(generateDesignColors, GenerateDesignColors::outputDirectory)
    }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
