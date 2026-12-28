# What an APK with openrig-face's camera needs from others (`Libraries` in the app's app.psd1, read by
# packaging/build-apk.ps1). Fetched once by packaging/fetch-libs.ps1 into
# .build/android-libs; a file with another checksum is refused.
#
# LiteRT runs the models; the models are from MediaPipe's Face Landmarker. Both Apache-2.0, (c)
# Google. Not MediaPipe's own Android library (tasks-vision): it can send usage reports to Google.
@(
    @{
        File   = "litert-2.4.2.aar"
        Url    = "https://dl.google.com/dl/android/maven2/com/google/ai/edge/litert/litert/2.4.2/litert-2.4.2.aar"
        Sha256 = "d57fc1475b85bad770c9cfd3cf6fecb75cb7d9b74029b9f1da3a7f9c314a9bd8"
        # Native library, one per ABI; its Java classes aren't used.
        Native = @("libLiteRt.so")
    }
    @{
        File   = "face_landmarker.task"
        Url    = "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task"
        Sha256 = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff"
        # Files that go into the APK's assets.
        Assets = @("face_detector.tflite", "face_landmarks_detector.tflite")
    }
)
