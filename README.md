## CA Analytics


[![Watch video](./asset/1.png)](./asset/1.mp4)


```
FA_HOME/
├── fa.exe
├── fa.db
├── static/
├── reports/
├── logs/
│   ├── fa.log
│   ├── jobrun-000102.log
│   └── jobrun-000101.log
├── jobs/
    ├── mas/
    │   ├── entry.R
    │   ├── app.R
    │   ├── report.qmd
    │   ├── script/
    │   ├── data/
    │   └── output/
    │       ├── sales.csv
    │       └── figures/
    └── sgx/
```


*Build from source*     


```bash
dpkg -l | grep mingw
sudo apt update && sudo apt install mingw-w64
x86_64-w64-mingw32-gcc --version

rustup target list --installed
rustup target add x86_64-pc-windows-gnu

cargo build --release --target x86_64-pc-windows-gnu
ls -lh target/x86_64-pc-windows-gnu/release/fa.exe
x86_64-w64-mingw32-objdump -p fa.exe | grep "DLL Name"

cp target/x86_64-pc-windows-gnu/release/fa.exe /mnt/c/Users/myfa/
cp -r static/ /mnt/c/Users/myfa/
```


*How to use*   
1. Run `cd myfa/ && ./fa.exe serve` in `git bash`. `fa` + `static/` are required.   
2. A job dir must contain either `entry.R`  or `entry.py`.   
2. Register jobs to db via `FA_JOB_DIR` (auto) or frontend analytics page (manual).   
3. A success `run_id` is determined by the exit status of `entry.R` or `entry.py`.   
3. Render `index.html` to `reports/run_id` if `report.qmd` exists before run.          
3. A independent child process is spawned for `app.R` or `app.py` of `job_id`.     


```bash
FA_JOB_DIR=/home/stli/stproj/trypy/ cargo run serve
command -v fa >/dev/null && eval "$(fa init bash)"
fa serve
fa watch
```


*To be decided*  
- [x] Web browser's session is not supported.   
- [x] `JobTriggerKind::Scheduled` and `JobStatusKind::Cancelled` are not in use.   
- [ ] `tracing` for `fa.log`  is not in use.   
- [ ] `fa.sh` exported env vars are not in use.    
- [ ] `install.sh` is on the way.   


*Appendix*   
[fa: v4](https://github.com/stewartli/fa)       
[fa: v3](https://github.com/stewartli/fa3)        
[fa: v2](https://github.com/stewartli/fa2)       
[fa: v1](https://github.com/stewartli/faudit)           

