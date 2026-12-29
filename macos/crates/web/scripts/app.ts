'use strict'
// Sorting takes effect as soon as it is chosen
for (const select of document.querySelectorAll('select[name=sort]')) {
  if (!(select instanceof HTMLSelectElement) || !select.form) continue
  const form = select.form
  form.classList.add('auto')
  select.addEventListener('change', () => form.requestSubmit())
}
