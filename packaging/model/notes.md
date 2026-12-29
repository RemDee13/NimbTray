The model that NimbTray can download to find pictures and videos by a description. The program takes it by itself, nothing here has to be opened by hand.

It is [SigLIP 2](https://huggingface.co/google/siglip2-base-patch32-256) by Google, under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0). It was changed: four bits stand for most weights, only the pieces of Russian and English words are left, and the files are packed with gzip. How it was made is in [model.py](https://github.com/RemDee13/NimbTray/blob/main/packaging/model/model.py).
