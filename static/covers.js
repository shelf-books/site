/** A cover that is still being made is asked for once more. */
const retry = (image) => {
  if (image.dataset.retried) return;
  image.dataset.retried = true;
  setTimeout(() => {
    image.src = image.src;
  }, 2000);
};

const retryImage = ({ target }) => target instanceof HTMLImageElement && retry(target);
document.addEventListener('error', retryImage, true);

for (const image of document.images) {
  if (image.complete && !image.naturalWidth) retry(image);
}
