import { TestBed } from '@angular/core/testing';
import { NgbModalModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { DownloadService } from './download.service';
import './testing/tauri-stub';

describe('DownloadService', () => {
  let service: DownloadService;

  beforeEach(() => {
    TestBed.configureTestingModule({
      // DownloadService dépend d'ErrorService, qui dépend de ToastrService et NgbModal.
      imports: [NgbModalModule, ToastrModule.forRoot()],
    });
    service = TestBed.inject(DownloadService);
  });

  it('should be created', () => {
    expect(service).toBeTruthy();
  });
});
