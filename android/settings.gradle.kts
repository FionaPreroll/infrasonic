// SPDX-License-Identifier: GPL-3.0-only
pluginManagement {
    repositories {
        google()
        // Maven Central's mirror on Google Cloud Storage before Maven Central, here and below:
        // Maven Central answers addresses it sees a lot of, such as CI runners, with 429 Too Many
        // Requests, at times for minutes. gradle/verification-metadata.xml checks every file
        // wherever it comes from.
        maven("https://maven-central.storage-download.googleapis.com/maven2/") { name = "MavenCentralMirror" }
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2/") { name = "MavenCentralMirror" }
        mavenCentral()
    }
}
rootProject.name = "infrasonic"
include(":app")
