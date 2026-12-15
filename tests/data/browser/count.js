// the page's external script
var beans = 0;
function set(n) {
  beans = n;
  document.getElementById('n').textContent = String(beans);
  document.title = beans + ' beans';
}
function add(k) { set(beans + k); }
