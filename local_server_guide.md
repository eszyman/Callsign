# High-Accuracy, Low-Latency Local STT on a GTX 1080 Ti (NVIDIA Parakeet TDT + Speaches)

If you are self-hosting an OpenAI-compatible Speech-to-Text (`/v1/audio/transcriptions`) endpoint for Push-to-Talk or VAD-segmented voice commands and want a major accuracy and speed upgrade over `faster-whisper-base`, **NVIDIA Parakeet TDT 0.6B** running inside **Speaches** works great on older Pascal GPUs like the **GTX 1080 Ti (11 GB)**.  

Keep in mind this needs to be setup in a Linux environment, I would recommend trying the Arch based Omarchy distro out simply because it was extremely fast to get setup (and this is all CLI stuff anyway) but any Linux will work.
If you are brand new to Linux, overall support will be better using a Debian based system like Mint or Ubuntu.  If you are already running Windows, look into 'WSL' which is Linux in a Powershell.

---

## 1. Model Overview

* **Model:** [`istupakov/parakeet-tdt-0.6b-v3-onnx`](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) (ONNX export of NVIDIA's `parakeet-tdt-0.6b-v3` for `onnx-asr`, licensed under CC-BY-4.0).
* **Architecture:** 600M-parameter **FastConformer-TDT** (Token-and-Duration Transducer). Unlike Whisper's encoder-decoder architecture, a TDT decoder predicts both tokens and frame durations jointly, skipping blank frames to transcribe short utterances in tens of milliseconds.
* **Key Benefits:**
  * **Native punctuation and capitalization** out of the box without a secondary post-processing model.
  * **High English accuracy** (~5.1%–6.8% WER across standard benchmarks) alongside support for 25 European languages.
  * **Compact footprint:** Uses ~2.4 GB of VRAM, leaving plenty of headroom on an 11 GB card to co-host local LLMs or TTS services.

---

## 2. GTX 1080 Ti (`sm_61` Pascal) Compatibility Rules

Getting modern ASR models running cleanly on a GTX 1080 Ti comes down to three hardware constraints:

1. **Pin CUDA 12.6.3:** Newer CUDA 12.8+/13.0 and PyTorch 2.8+ builds dropped Pascal (`sm_61`) kernel support. Using a `cuda-12.6.3` container image preserves full `sm_61` GPU acceleration.
2. **Use Standard Full-Precision ONNX (Avoid `FP16`):** The 1080 Ti lacks Tensor Cores and throttles native `FP16` throughput to 1/64th the rate of `FP32`. Running the standard unquantized ONNX weights avoids the Pascal `FP16` bottleneck with zero quantization loss.
3. **Use Speaches `0.9.0+`:** Older `:latest-cuda` (`0.8.x`) tags only support Whisper models; upgrading to `0.9.0-rc.3-cuda-12.6.3` adds Parakeet ONNX support while retaining CUDA 12.6.3 compatibility.

---

## 3. Deployment Guide

### Step 1: Start the CUDA 12.6.3 Speaches Container

Launch `speaches:0.9.0-rc.3-cuda-12.6.3` with GPU passthrough, a persistent Hugging Face cache volume, and `STT_MODEL_TTL=-1` so the model stays resident in VRAM between voice commands:

```bash
docker run -d \
  --name faster-whisper \
  --restart unless-stopped \
  --gpus all \
  -p 8000:8000 \
  -v ~/.cache/huggingface:/home/ubuntu/.cache/huggingface \
  -e STT_MODEL_TTL=-1 \
  ghcr.io/speaches-ai/speaches:0.9.0-rc.3-cuda-12.6.3
```

### Step 2: Register and Download the Complete ONNX Snapshot

Register the model in Speaches' API, then run `snapshot_download` inside the container so Hugging Face fetches all required files—including `config.json` and the ~2.44 GB `encoder-model.onnx.data` external weights file that the API download endpoint alone can omit:

```bash
curl -X POST "http://127.0.0.1:8000/v1/models/istupakov%2Fparakeet-tdt-0.6b-v3-onnx"
docker exec faster-whisper python3 -c "from huggingface_hub import snapshot_download; snapshot_download('istupakov/parakeet-tdt-0.6b-v3-onnx')"
```

### Step 3: Verify Locally and Configure the Client App

Test transcription against `/v1/audio/transcriptions`:

```bash
curl -s -X POST "http://127.0.0.1:8000/v1/audio/transcriptions" \
  -F "file=@/tmp/test.wav" \
  -F "model=istupakov/parakeet-tdt-0.6b-v3-onnx"
```

Once verified, configure Callsign (your OpenAI-compatible client app) with:

* **Server / Base URL:** `http://YOUR_SERVER_IP:8000/v1` *(use lowercase `/v1`, and do not append `/audio/transcriptions`)*
* **Model:** `istupakov/parakeet-tdt-0.6b-v3-onnx`
* **Encryption Key:** Not required.
